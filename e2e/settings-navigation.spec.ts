// SPDX-License-Identifier: MIT

import { test, expect } from './support/fixtures';

/**
 * 主流程 3：设置导航。
 * 设置页是 hash 路由（router.ts），点击 NavRail 的「设置」从 chat 切到 providers
 * 子页；再验证直达 #/mcp 与回到会话。纯前端路由 + IPC 列表命令（shim 回空集合）。
 */
test.describe('设置导航主流程', () => {
  test('从一级导航进入 provider 设置并直达 MCP 设置', async ({ page }) => {
    await page.goto('/');
    await expect(page.getByRole('navigation', { name: 'Primary navigation' })).toBeVisible();

    // 一级导航「设置」是指向 #/providers 的链接（NavRail）。
    // 用 nav 内 href 结构化定位，避免折叠成纯图标时无可访问文本名、
    // 以及与对话头部「MCP 设置」链接（同样含“设置”字样）撞车。
    const settingsEntry = page.locator(
      'nav[aria-label="Primary navigation"] a[href="#/providers"]'
    );
    await settingsEntry.click();
    await expect(page).toHaveURL(/#\/providers/);
    await expect(page.getByRole('heading', { name: 'Model provider settings' })).toBeVisible();

    // 直达 MCP 子页（SettingsShell 五层分区导航）。
    await page.goto('/#/mcp');
    await expect(page).toHaveURL(/#\/mcp/);
    await expect(page.getByRole('heading', { name: 'MCP server settings' })).toBeVisible();
  });

  test('从设置回到会话页', async ({ page }) => {
    await page.goto('/#/providers');
    await expect(page.getByRole('heading', { name: 'Model provider settings' })).toBeVisible();

    // 回到会话：一级导航「会话」指向 #/（同用 href 结构化定位）。
    const chatEntry = page.locator('nav[aria-label="Primary navigation"] a[href="#/"]');
    await chatEntry.click();
    await expect(page).toHaveURL(/#\/$/);
    // 回到对话工作区（输入框存在即证明 ChatRoute 重新挂载）。
    await expect(page.getByLabel('Chat message input')).toBeVisible();
  });
});
