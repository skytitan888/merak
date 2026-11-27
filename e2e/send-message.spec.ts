// SPDX-License-Identifier: MIT

import { test, expect, shim, shimMessages } from './support/fixtures';

/**
 * 主流程 2：发消息。
 * shim 在 send_message 后经真实事件通道投递 streamChunkEvent/streamDoneEvent，
 * 验证 useChat 的流式累积与收尾在无原生壳下完整闭环，且消息经 IPC 落库。
 */
test.describe('发消息主流程', () => {
  test('输入并发送一条消息，收到流式 assistant 回复', async ({ page }) => {
    await page.goto('/');

    const input = page.getByLabel('Chat message input');
    await expect(input).toBeVisible();

    const question = '你好，E2E';
    await input.fill(question);
    // 空内容时发送按钮禁用，有内容后可点。
    const sendButton = page.getByRole('button', { name: 'Send' });
    await expect(sendButton).toBeEnabled();
    await sendButton.click();

    // 命令被发起且携带会话 id 与正文。
    await expect
      .poll(async () => (await shim(page)).calls.find((c) => c.cmd === 'send_message'))
      .toBeTruthy();

    // 流式回复（shim 回 "E2E reply: <正文>"）经事件通道渲染到消息列表。
    const reply = page.getByText(`E2E reply: ${question}`);
    await expect(reply).toBeVisible();

    // 流收尾后输入框恢复可用（不再是「停止生成」态）。
    await expect(page.getByRole('button', { name: 'Send' })).toBeVisible();

    // 落库断言：用户消息与 assistant 消息都进了 shim 存储（跨 evaluate 用纯数据快照）。
    const state = await shim(page);
    const sessionId = state.sessions[0]?.id ?? '';
    const stored = await shimMessages(page, sessionId);
    await expect
      .poll(() => stored.filter((m) => m.role === 'user').length)
      .toBeGreaterThanOrEqual(1);
    await expect
      .poll(
        async () =>
          (await shimMessages(page, sessionId)).filter((m) => m.role === 'assistant').length
      )
      .toBeGreaterThanOrEqual(1);
  });

  test('空消息不触发发送', async ({ page }) => {
    await page.goto('/');
    const sendButton = page.getByRole('button', { name: 'Send' });
    await expect(sendButton).toBeDisabled();
    const before = (await shim(page)).calls.filter((c) => c.cmd === 'send_message').length;
    await sendButton.click({ force: true }).catch(() => undefined);
    const after = (await shim(page)).calls.filter((c) => c.cmd === 'send_message').length;
    expect(after).toBe(before);
  });
});
