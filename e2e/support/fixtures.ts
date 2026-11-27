// SPDX-License-Identifier: MIT

import { test as base, expect, type Page } from '@playwright/test';

import { tauriShimInit } from './tauriShim';

/**
 * E2E 共享 fixture：每个页面文档创建后、应用脚本执行前注入 Tauri 替身，
 * 保证纯 React SPA 在无原生壳的浏览器里走真实 ipc/useEvent 路径。
 * 不导出 window 句柄给 Node 侧——断言一律经 page.evaluate 读 __merakE2E。
 */
export const test = base.extend({
  page: async ({ page }, use) => {
    await page.addInitScript(tauriShimInit);
    await use(page);
  },
});

export { expect };

/**
 * 在页面侧读取 shim 调试句柄的纯数据快照（仅断言用，应用代码不依赖）。
 * page.evaluate 跨边界只回传可结构化克隆的数据——函数会被剥离，
 * 因此这里只返回数组快照；需要按会话取消息时用 {@link shimMessages}。
 */
export async function shim(page: Page): Promise<{
  calls: { cmd: string }[];
  unknownCommands: string[];
  sessions: Array<{ id: string; title: string; archived: boolean }>;
}> {
  return page.evaluate(() => {
    const handle = window.__merakE2E as {
      calls: { cmd: string }[];
      unknownCommands: string[];
      sessions: () => Array<{ id: string; title: string; archived: boolean }>;
    };
    return {
      calls: handle.calls,
      unknownCommands: handle.unknownCommands,
      sessions: handle.sessions(),
    };
  });
}

/** 在页面内按会话 id 求值消息快照（sessionId 作为参数传入，不在 Node 侧持有函数）。 */
export async function shimMessages(
  page: Page,
  sessionId: string
): Promise<Array<{ role: string; content: string }>> {
  return page.evaluate((id) => {
    const handle = window.__merakE2E as {
      messages: (sid: string) => Array<{ role: string; content: string }>;
    };
    return handle.messages(id);
  }, sessionId);
}
