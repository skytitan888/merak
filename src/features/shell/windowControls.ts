// SPDX-License-Identifier: MIT

/**
 * 窗口控制适配器（M1S7 自定义标题栏）。
 *
 * 把 Tauri 2 的窗口操作收口到一个可注入接口：生产用 {@link tauriWindowControls}
 * 经 @tauri-apps/api/window 调 core:window 插件；测试传假实现，绕开 jsdom 没有
 * Tauri internals、mockTauri 也未建模 window 插件的问题。组件本身不直接 import
 * Tauri 运行时，保证纯逻辑可在 RTL 里完整测（与 M1S24/S25 的「平台无关核心 +
 * 平台薄壳」分层一致）。
 */
export interface WindowControls {
  minimize(): Promise<void>;
  toggleMaximize(): Promise<void>;
  /**
   * 关闭窗口。生产仍走原生 CloseRequested → intercept_close_to_tray（隐藏到托盘），
   * 真正退出由托盘菜单承担，故这里语义是「关闭/收起」而非退出进程。
   */
  close(): Promise<void>;
}

/** 测试/非 Tauri 环境的无操作实现：保留调用记录但不触碰任何运行时。 */
export function createNoopWindowControls(): WindowControls & {
  calls: ('minimize' | 'toggleMaximize' | 'close')[];
} {
  const calls: ('minimize' | 'toggleMaximize' | 'close')[] = [];
  return {
    calls,
    minimize: () => {
      calls.push('minimize');
      return Promise.resolve();
    },
    toggleMaximize: () => {
      calls.push('toggleMaximize');
      return Promise.resolve();
    },
    close: () => {
      calls.push('close');
      return Promise.resolve();
    },
  };
}

/**
 * 生产适配器：动态 import 保证非 Tauri 环境（Vite 预览/jsdom）加载本模块不抛错，
 * 仅在真正点击时才解析 Tauri 运行时；任何失败都向上抛由调用方决定提示策略。
 */
export function tauriWindowControls(): WindowControls {
  return {
    minimize: async () => {
      const { getCurrentWindow } = await import('@tauri-apps/api/window');
      await getCurrentWindow().minimize();
    },
    toggleMaximize: async () => {
      const { getCurrentWindow } = await import('@tauri-apps/api/window');
      await getCurrentWindow().toggleMaximize();
    },
    close: async () => {
      const { getCurrentWindow } = await import('@tauri-apps/api/window');
      await getCurrentWindow().close();
    },
  };
}
