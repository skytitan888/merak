// SPDX-License-Identifier: MIT

import { test, expect } from './support/fixtures';

/**
 * 多 agent 看板（M2S10）路由与空态主流程。
 * 看板是 hash 路由（router.ts '#/board'），NavRail 入口已从 Coming soon 占位接线为真实链接。
 * 纯前端路由：无 run 时 BoardPanel 渲染空态，不主动发 get_board_snapshot（boardId 只来自事件）。
 */
test.describe('多 agent 看板导航', () => {
  test('从一级导航进入看板并渲染空态', async ({ page }) => {
    await page.goto('/');
    await expect(page.getByRole('navigation', { name: 'Primary navigation' })).toBeVisible();

    // NavRail 的看板入口是指向 #/board 的链接（href 结构化定位，避免折叠态无可访问文本）。
    const boardEntry = page.locator(
      'nav[aria-label="Primary navigation"] a[href="#/board"]'
    );
    await boardEntry.click();
    await expect(page).toHaveURL(/#\/board/);

    const heading = page.getByRole('heading', { name: 'Multi-agent board' });
    await expect(heading).toBeVisible();
    await expect(page.getByText('No agent run yet')).toBeVisible();
    // 空态不渲染 run 列表的 live region。
    await expect(page.getByRole('log')).toHaveCount(0);
  });

  test('直达 #/board 不回退到 ComingSoon 占位', async ({ page }) => {
    await page.goto('/#/board');
    await expect(page).toHaveURL(/#\/board/);
    // 真实面板标题与空态同时可见即证明渲染的是 BoardPanel；
    // 注意「Coming soon」文案仍合法存在于 NavRail 其余禁用入口的 tooltip，不在此断言。
    await expect(page.getByRole('heading', { name: 'Multi-agent board' })).toBeVisible();
    await expect(page.getByText('No agent run yet')).toBeVisible();
  });
});
