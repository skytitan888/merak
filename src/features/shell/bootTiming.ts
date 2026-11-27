// SPDX-License-Identifier: MIT

/**
 * 冷启动打点（M1S4）。
 *
 * 桌面端冷启动分两段：原生进程/窗口创建（Tauri 侧，M1S2 WebView E2E 才能测）与
 * WebView 内 JS 引导（本模块）。这里只测后者——从模块求值到 React 首次提交的毫秒数，
 * 用可注入时钟保证单测确定性，不依赖真实 Performance API。
 *
 * 数据只写 window 上的调试字段与开发期 console，不上报、不联网（对齐 telemetry 默认关）。
 */

export interface BootClock {
  /** 单调毫秒时间源；生产用 performance.now，测试注入固定步进。 */
  now(): number;
}

export interface BootTiming {
  /** 模块求值起点（近似 index.html 加载后的最早 JS 时刻）。 */
  readonly originMs: number;
  /** React 首次提交完成时刻，未标记前为 null。 */
  readonly firstCommitMs: number | null;
  /** origin→firstCommit 的耗时；未标记前为 null。 */
  readonly bootDurationMs: number | null;
}

/** 挂在 window 上的调试键，供真机/CI 用 WebView 控制台或 E2E 读取。 */
export const BOOT_TIMING_WINDOW_KEY = 'merakBootTiming';

function defaultClock(): BootClock {
  if (typeof performance !== 'undefined' && typeof performance.now === 'function') {
    return { now: () => performance.now() };
  }
  // jsdom/异常环境兜底：Date.now 不是单调时钟但保证不崩。
  return { now: () => Date.now() };
}

/**
 * 创建一次启动计时。模块顶层应只调一次；测试可反复 new。
 * origin 在构造瞬间采样，代表引导代码开始执行的基线。
 */
export function createBootTiming(clock: BootClock = defaultClock()): {
  timing: BootTiming;
  /** React 首次提交后调用，幂等（重复调用以首次为准，避免 StrictMode 双提交污染）。 */
  markFirstCommit: () => number;
} {
  const originMs = clock.now();
  let firstCommitMs: number | null = null;

  const timing: BootTiming = {
    originMs,
    get firstCommitMs() {
      return firstCommitMs;
    },
    get bootDurationMs() {
      return firstCommitMs === null ? null : firstCommitMs - originMs;
    },
  };

  const markFirstCommit = (): number => {
    if (firstCommitMs === null) {
      firstCommitMs = clock.now();
      if (typeof window !== 'undefined') {
        // 不覆盖既有对象，挂载只读快照供 E2E/控制台读取。
        Object.defineProperty(window, BOOT_TIMING_WINDOW_KEY, {
          value: { originMs, firstCommitMs, bootDurationMs: firstCommitMs - originMs },
          configurable: true,
          writable: false,
        });
      }
      if (typeof console !== 'undefined' && import.meta.env?.DEV) {
        // 仅开发期打印，release 保持静默。
        console.info(`[boot] first commit in ${firstCommitMs - originMs}ms`);
      }
    }
    return firstCommitMs;
  };

  return { timing, markFirstCommit };
}
