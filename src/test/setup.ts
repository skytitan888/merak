// SPDX-License-Identifier: MIT

/**
 * Vitest 全局测试装配（E1S5）。
 *
 * 每个测试文件执行前运行一次，做两件事：
 * 1. 注册 @testing-library/jest-dom 扩展匹配器（toBeInTheDocument 等）；
 * 2. 注入最小化的 Tauri 运行时替身，让 isTauriRuntime() 在测试中返回 true，
 *    并把 IPC 命令与事件接到内存实现上——组件因此能在 jsdom 里跑真实的 ipc/useEvent 路径，
 *    而不是逐个 vi.mock 模块。具体命令返回值用 mockTauriRuntime 按用例覆盖。
 */
import '@testing-library/jest-dom/vitest';
import { afterEach } from 'vitest';
import { cleanup } from '@testing-library/react';

import { installMockTauriRuntime, resetMockTauriRuntime } from './mockTauri';

installMockTauriRuntime();

// 每个用例后卸载 React 树并复位替身，避免断言/监听泄漏到下一个文件。
afterEach(() => {
  cleanup();
  resetMockTauriRuntime();
});
