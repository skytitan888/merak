// SPDX-License-Identifier: MIT

import { afterEach, describe, expect, it } from 'vitest';

import { BOOT_TIMING_WINDOW_KEY, createBootTiming } from './bootTiming';

/** 固定步进时钟：每次 now() 前进 stepMs，测试确定性，不依赖真实 performance。 */
function steppingClock(stepMs: number, start = 1000): { now: () => number } {
  let current = start;
  return {
    now: () => {
      const value = current;
      current += stepMs;
      return value;
    },
  };
}

describe('createBootTiming', () => {
  afterEach(() => {
    // @ts-expect-error 测试清理挂在 window 上的调试快照。
    delete window[BOOT_TIMING_WINDOW_KEY];
  });

  it('首次提交前 bootDurationMs 为 null，提交后给出耗时', () => {
    const { timing, markFirstCommit } = createBootTiming(steppingClock(50));
    expect(timing.originMs).toBe(1000);
    expect(timing.firstCommitMs).toBeNull();
    expect(timing.bootDurationMs).toBeNull();

    const committedAt = markFirstCommit();
    expect(committedAt).toBe(1050);
    expect(timing.firstCommitMs).toBe(1050);
    expect(timing.bootDurationMs).toBe(50);
  });

  it('重复 markFirstCommit 幂等，以首次为准（StrictMode 双提交不污染）', () => {
    const { timing, markFirstCommit } = createBootTiming(steppingClock(10));
    const first = markFirstCommit();
    const second = markFirstCommit();
    const third = markFirstCommit();
    expect(second).toBe(first);
    expect(third).toBe(first);
    expect(timing.bootDurationMs).toBe(10);
  });

  it('把只读快照挂到 window 供 E2E/控制台读取', () => {
    const { markFirstCommit } = createBootTiming(steppingClock(25));
    markFirstCommit();
    const snapshot = (window as unknown as Record<string, unknown>)[BOOT_TIMING_WINDOW_KEY] as {
      originMs: number;
      firstCommitMs: number;
      bootDurationMs: number;
    };
    expect(snapshot.bootDurationMs).toBe(25);
    // writable:false：严格模式（vitest 转译后模块即严格模式）下整体重赋值抛 TypeError，
    // 测量快照不可被外部篡改。
    expect(() => {
      (window as unknown as Record<string, unknown>)[BOOT_TIMING_WINDOW_KEY] = {
        tampered: true,
      };
    }).toThrow(TypeError);
  });
});
