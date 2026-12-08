// SPDX-License-Identifier: MIT

//! 屏幕帧编码（M1S26）：把 GDI 原生 BGRA 位图转成多模态接口可消费的 PNG data URL。
//!
//! # 为什么编码放在这里而不是 [`super::vision`]
//!
//! [`super::vision`] 的 ADR-0058 约束是核心端口层不引图像库、位图保留 GDI 原生
//! BGRA 自底上行序，由“最终消费方（VLM 编码器）”转换。本模块就是那个消费方：
//! 它是 computer-use 的集成编码层，唯一允许依赖 `png`/`base64` 的地方，端口层
//! （[`super::vision`]）依旧零图像依赖、可纯逻辑单测。
//!
//! # 颜色与行序
//!
//! GDI `GetDIBits`（32bpp、正高度）产出的是 **BGRA、自底向上（bottom-up）** 字节；
//! PNG/`image` 生态期望 **RGBA、自顶向下（top-down）**。这里逐像素交换 R/B 并按行
//! 翻转，alpha 原样保留（GDI 32bpp 的 alpha 通常为 0，多数解码器容忍，不做填充以免
//! 篡改截图语义）。

use base64::Engine as _;
use png::Encoder;

use super::error::{ComputerUseError, ComputerUseResult};
use super::vision::ScreenFrame;

/// data URL 的 MIME 前缀（PNG）。
pub const PNG_DATA_URL_PREFIX: &str = "data:image/png;base64,";

/// 把一帧 BGRA bottom-up 位图编码为 PNG 字节。
///
/// # Errors
///
/// 维度转换溢出或 PNG 编码失败时返回 [`ComputerUseError::Capture`]
/// （编码是截图通道的下游，复用捕获错误码，不新增前端契约）。
pub fn encode_png(frame: &ScreenFrame) -> ComputerUseResult<Vec<u8>> {
    let width = usize::try_from(frame.width)
        .map_err(|_| ComputerUseError::Capture("frame width does not fit usize".to_string()))?;
    let height = usize::try_from(frame.height)
        .map_err(|_| ComputerUseError::Capture("frame height does not fit usize".to_string()))?;

    // BGRA bottom-up → RGBA top-down。逐行倒序读取，行内交换 B 与 R。
    let mut rgba = Vec::with_capacity(frame.bgra.len());
    for row in (0..height).rev() {
        let row_start = row * width * 4;
        for col in 0..width {
            let i = row_start + col * 4;
            // ScreenFrame::new 已保证 bgra.len() == width*height*4，索引安全。
            rgba.push(frame.bgra[i + 2]); // R（原 B 位置的对侧）
            rgba.push(frame.bgra[i + 1]); // G
            rgba.push(frame.bgra[i]); // B
            rgba.push(frame.bgra[i + 3]); // A
        }
    }

    let mut png_bytes = Vec::new();
    let mut encoder = Encoder::new(&mut png_bytes, frame.width, frame.height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder
        .write_header()
        .map_err(|err| ComputerUseError::Capture(format!("PNG header failed: {err}")))?;
    writer
        .write_image_data(&rgba)
        .map_err(|err| ComputerUseError::Capture(format!("PNG write failed: {err}")))?;
    writer
        .finish()
        .map_err(|err| ComputerUseError::Capture(format!("PNG finish failed: {err}")))?;
    Ok(png_bytes)
}

/// 把一帧编码为可直接放进多模态 `image_url` 的 data URL（`data:image/png;base64,...`）。
///
/// # Errors
///
/// 同 [`encode_png`]；base64 编码本身不会失败。
pub fn encode_data_url(frame: &ScreenFrame) -> ComputerUseResult<String> {
    let png_bytes = encode_png(frame)?;
    let b64 = base64::engine::general_purpose::STANDARD.encode(png_bytes);
    Ok(format!("{PNG_DATA_URL_PREFIX}{b64}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 构造 2×1 的 BGRA 帧：唯一一行（bottom-up 下也是首行）两像素。
    fn sample_frame() -> ScreenFrame {
        // 像素0：B=255,G=0,R=0,A=255（纯蓝）；像素1：B=0,G=0,R=255,A=255（纯红）。
        let bgra = vec![
            255, 0, 0, 255, // px0 BGRA 蓝
            0, 0, 255, 255, // px1 BGRA 红
        ];
        ScreenFrame::new(2, 1, bgra).unwrap()
    }

    #[test]
    fn bgra_bottom_up_becomes_rgba_png() {
        let png_bytes = encode_png(&sample_frame()).unwrap();
        // PNG 魔数（8 字节签名）。
        assert_eq!(&png_bytes[..8], &[137, 80, 78, 71, 13, 10, 26, 10]);

        // 往返解码，验证颜色通道交换与行序。
        let decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
        let mut reader = decoder.read_info().unwrap();
        let mut buf = vec![0u8; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut buf).unwrap();
        assert_eq!(info.width, 2);
        assert_eq!(info.height, 1);
        assert_eq!(info.color_type, png::ColorType::Rgba);
        // px0 蓝 → RGBA(0,0,255,255)；px1 红 → RGBA(255,0,0,255)。
        assert_eq!(&buf[..4], &[0, 0, 255, 255]);
        assert_eq!(&buf[4..8], &[255, 0, 0, 255]);
    }

    #[test]
    fn row_order_flips_for_two_row_frame() {
        // 2×2：top 行红、bottom 行蓝（bottom-up 存储时蓝在前）。
        let mut bgra = Vec::new();
        // bottom row（存储第 0 行）= 两蓝像素
        bgra.extend_from_slice(&[255, 0, 0, 255, 255, 0, 0, 255]);
        // top row（存储第 1 行）= 两红像素
        bgra.extend_from_slice(&[0, 0, 255, 255, 0, 0, 255, 255]);
        let frame = ScreenFrame::new(2, 2, bgra).unwrap();

        let png_bytes = encode_png(&frame).unwrap();
        let decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
        let mut reader = decoder.read_info().unwrap();
        let mut buf = vec![0u8; reader.output_buffer_size().unwrap()];
        reader.next_frame(&mut buf).unwrap();
        // 解码后 top-down：首行应为红（原存储末行翻转上来）。
        assert_eq!(&buf[..4], &[255, 0, 0, 255]);
        // 末行为蓝。
        assert_eq!(&buf[12..16], &[0, 0, 255, 255]);
    }

    #[test]
    fn data_url_has_png_mime_prefix_and_decodes() {
        let url = encode_data_url(&sample_frame()).unwrap();
        assert!(url.starts_with(PNG_DATA_URL_PREFIX));
        let b64 = url.strip_prefix(PNG_DATA_URL_PREFIX).unwrap();
        let decoded = base64::engine::general_purpose::STANDARD
            .decode(b64)
            .unwrap();
        assert_eq!(&decoded[..8], &[137, 80, 78, 71, 13, 10, 26, 10]);
    }
}
