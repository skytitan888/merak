// SPDX-License-Identifier: MIT

//! Windows GDI 屏幕截图实现（M1S26）。
//!
//! 用经典 GDI「屏幕 DC → 兼容内存 DC → 兼容位图 → BitBlt → GetDIBits」
//! 离屏拷贝主显示器，产出 [`super::vision::ScreenFrame`]（32bpp BGRA、自底上行序）。
//! 这是 UIA 元素树不可用时的 VLM 兜底通道的**帧来源**；本模块不做 VLM 调用、
//! 不做坐标点击（后者接 M1S25 执行器），也不引入图像编码库。
//!
//! 已知边界（ADR-0058）：
//! - GDI BitBlt 对部分硬件加速/受保护内容（DRM 视频、部分全屏游戏）可能截到黑帧，
//!   真实 VLM 管线接入时由调用方校验帧内容；Windows.Graphics.Capture 留后续评估。
//! - 仅截主显示器（GetDC(NULL)），多显示器合并/选屏是后续工作。
//! - DPI：取物理像素尺寸（HORZRES/VERTRES），帧坐标系即物理像素，不做虚拟化缩放。
//!
//! # SAFETY 总则
//! workspace 默认 `deny(unsafe_code)`，本模块模块级最小开口；每个 unsafe 块就近注释
//! 调用约定。所有 GDI 句柄走 RAII 守卫（[`GdiBitmap`]）释放，错误路径不泄漏；
//! 不接收裸指针入参、不 panic、不创建内核持久对象。
#![allow(unsafe_code)]

use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits,
    GetDeviceCaps, ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
    HORZRES, SRCCOPY, VERTRES,
};

use super::error::{ComputerUseError, ComputerUseResult};
use super::vision::{ScreenCapturer, ScreenFrame};

/// GDI 位图 RAII 守卫：显式 dispose 时 DeleteObject，错误路径不泄漏。
struct GdiBitmap(windows::Win32::Graphics::Gdi::HBITMAP);

impl GdiBitmap {
    fn new(handle: windows::Win32::Graphics::Gdi::HBITMAP) -> Self {
        Self(handle)
    }

    fn dispose(self) {
        // SAFETY: 句柄由本模块 CreateCompatibleBitmap 取得且仅释放一次；
        // DeleteObject 对仍被 DC 选中的位图会失败，但我们在释放前已 SelectObject 还原。
        unsafe {
            let _ = DeleteObject(self.0.into());
        }
    }
}

/// 兼容内存 DC 的 RAII 守卫：Drop 时 DeleteDC。
struct MemoryDc(windows::Win32::Graphics::Gdi::HDC);

impl Drop for MemoryDc {
    fn drop(&mut self) {
        // SAFETY: self.0 由 CreateCompatibleDC 成功返回，DeleteDC 仅释放该内存 DC，
        // 不影响屏幕 DC；失败无可恢复动作，故意忽略返回值。
        unsafe {
            let _ = DeleteDC(self.0);
        }
    }
}

/// 基于 GDI 的主显示器截图器（无状态，可跨线程共享；GDI 句柄在调用内创建释放）。
#[derive(Debug, Clone, Copy, Default)]
pub struct GdiScreenCapturer;

impl GdiScreenCapturer {
    #[must_use]
    pub fn new() -> Self {
        Self
    }
}

impl ScreenCapturer for GdiScreenCapturer {
    fn capture_primary_screen(&self) -> ComputerUseResult<ScreenFrame> {
        // SAFETY: GetDC(NULL) 取整屏 DC，hwnd=None 表示屏幕；返回的 HDC 须配对
        // ReleaseDC。作用域结束前无条件释放，错误提前返回也经下面的配对调用覆盖。
        let screen_dc = unsafe { GetDC(None) };
        if screen_dc.is_invalid() {
            return Err(ComputerUseError::Capture(
                "GetDC(NULL) returned no screen device context".into(),
            ));
        }

        // 用内部作用域确保 ReleaseDC 在任何提前返回前都被执行。
        let frame = capture_from_screen_dc(screen_dc);

        // SAFETY: 与 GetDC 配对；hwnd=None 与取句柄时一致。返回值非关键，忽略。
        unsafe {
            let _ = ReleaseDC(None, screen_dc);
        }
        frame
    }
}

/// 在已取得屏幕 DC 的前提下完成离屏拷贝与像素读取。
fn capture_from_screen_dc(
    screen_dc: windows::Win32::Graphics::Gdi::HDC,
) -> ComputerUseResult<ScreenFrame> {
    // SAFETY: GetDeviceCaps 对有效 HDC 只读查询尺寸；HORZRES/VERTRES 返物理像素。
    let (width, height) = unsafe {
        let w = GetDeviceCaps(Some(screen_dc), HORZRES);
        let h = GetDeviceCaps(Some(screen_dc), VERTRES);
        (w, h)
    };
    if width <= 0 || height <= 0 {
        return Err(ComputerUseError::Capture(format!(
            "screen device reported invalid dimensions {width}x{height}"
        )));
    }
    let width = u32::try_from(width).unwrap_or(0);
    let height = u32::try_from(height).unwrap_or(0);

    // SAFETY: 以屏幕 DC 为模板建内存 DC；失败返回无效 HDC，显式判空。
    let memory_dc = unsafe { CreateCompatibleDC(Some(screen_dc)) };
    if memory_dc.is_invalid() {
        return Err(ComputerUseError::Capture(
            "CreateCompatibleDC failed".into(),
        ));
    }
    let _memory_dc_guard = MemoryDc(memory_dc);

    // SAFETY: 兼容位图尺寸与屏幕一致；失败返回无效 HBITMAP，显式判空。
    let bitmap = unsafe { CreateCompatibleBitmap(screen_dc, width as i32, height as i32) };
    if bitmap.is_invalid() {
        return Err(ComputerUseError::Capture(
            "CreateCompatibleBitmap failed".into(),
        ));
    }
    let bitmap_guard = GdiBitmap::new(bitmap);

    // SAFETY: 把位图选入内存 DC，保存原对象以便还原；HBITMAP→HGDIOBJ 显式 into。
    let previous = unsafe { SelectObject(memory_dc, bitmap.into()) };
    if previous.is_invalid() {
        bitmap_guard.dispose();
        return Err(ComputerUseError::Capture(
            "SelectObject(bitmap) failed".into(),
        ));
    }

    // SAFETY: BitBlt 把整屏（0,0 起 width×height）SRCCOPY 到内存 DC；
    // 目标 DC 按值传、源 DC 走 Option，两 DC 尺寸已对齐。失败转 Capture 错误。
    let blt = unsafe {
        BitBlt(
            memory_dc,
            0,
            0,
            width as i32,
            height as i32,
            Some(screen_dc),
            0,
            0,
            SRCCOPY,
        )
    };
    if blt.is_err() {
        // 还原 DC 选择后再释放位图。
        unsafe {
            let _ = SelectObject(memory_dc, previous);
        }
        bitmap_guard.dispose();
        return Err(ComputerUseError::Capture("BitBlt failed".into()));
    }

    // 32bpp BGRA、自底上行序：biHeight 传正数 = bottom-up DIB，与 GetDIBits 原生布局一致。
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: core::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width as i32,
            biHeight: height as i32,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            biSizeImage: width
                .checked_mul(height)
                .and_then(|n| n.checked_mul(4))
                .unwrap_or(0),
            biXPelsPerMeter: 0,
            biYPelsPerMeter: 0,
            biClrUsed: 0,
            biClrImportant: 0,
        },
        bmiColors: [Default::default()],
    };

    let mut buffer = vec![0u8; (width as usize) * (height as usize) * 4];

    // SAFETY: lpvBits 指向长度恰为 width×height×4 的 Vec 缓冲区，生命周期覆盖调用；
    // GetDIBits 按 bmiHeader 写入，不越界（调用方保证尺寸与位图一致）。
    let scanned = unsafe {
        GetDIBits(
            memory_dc,
            bitmap,
            0,
            height,
            Some(buffer.as_mut_ptr() as *mut core::ffi::c_void),
            &mut info,
            DIB_RGB_COLORS,
        )
    };

    // 无论读取成败，先还原内存 DC 的原选择对象，再让守卫释放位图/DC。
    // SAFETY: previous 是本函数早先 SelectObject 返回的原对象，还原合法。
    unsafe {
        let _ = SelectObject(memory_dc, previous);
    }
    bitmap_guard.dispose();

    if scanned == 0 {
        return Err(ComputerUseError::Capture(
            "GetDIBits returned 0 scan lines".into(),
        ));
    }
    if u32::try_from(scanned).unwrap_or(0) != height {
        return Err(ComputerUseError::Capture(format!(
            "GetDIBits returned {scanned} scan lines, expected {height}"
        )));
    }

    // 经平台无关构造器做最终自洽校验（零尺寸/长度不符在那里统一拦截）。
    ScreenFrame::new(width, height, buffer)
}

#[cfg(test)]
mod tests {
    //! GDI 集成测试只验证「真实截屏返回自洽帧」这一可在 CI Windows runner 复现的性质；
    //! 具体像素内容随桌面环境变化，不断言颜色。沙箱 Job 不阻止同进程 GDI（区别于跨进程 UIA）。

    use super::*;

    #[test]
    fn capturer_returns_well_formed_primary_screen_frame() {
        let capturer = GdiScreenCapturer::new();
        match capturer.capture_primary_screen() {
            Ok(frame) => {
                assert!(frame.width > 0 && frame.height > 0);
                assert_eq!(
                    frame.bgra.len(),
                    frame.width as usize * frame.height as usize * 4
                );
                // 构造器已保证长度，这里再确认像素计数口径一致。
                assert_eq!(frame.pixel_count() * 4, frame.bgra.len());
            }
            // 无交互桌面的极特殊 CI 环境允许失败关闭，但必须是稳定 Capture 码。
            Err(err) => assert_eq!(err.code(), "computeruse.capture_failed"),
        }
    }
}
