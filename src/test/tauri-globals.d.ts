// SPDX-License-Identifier: MIT

/**
 * Tauri 2 注入到 WebView 的运行时全局（仅测试路径使用）。
 *
 * 生产代码统一经 src/lib/ipc 访问，不直接触碰这些全局；测试替身（src/test/mockTauri.ts）
 * 需要按 @tauri-apps/api 的真实调用约定挂载它们，这里给出最小结构声明让测试类型收敛。
 * 真实运行时由 Tauri 内核提供，字段比这里更丰富，声明只覆盖测试实际用到的部分。
 */
interface TauriTestInternals {
  invoke: (cmd: string, args?: Record<string, unknown>) => Promise<unknown>;
  transformCallback: (cb: (message: unknown) => void, once?: boolean) => number;
  unregisterCallback: (id: number) => void;
  metadata: {
    currentWindow: { label: string };
    currentWebview: { label: string };
  };
}

interface TauriEventPluginInternals {
  unregisterListener: (event: string, eventId: number) => void;
}

interface Window {
  __TAURI_INTERNALS__?: TauriTestInternals;
  __TAURI_EVENT_PLUGIN_INTERNALS__?: TauriEventPluginInternals;
}
