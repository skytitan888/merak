// SPDX-License-Identifier: MIT

import AxeBuilder from '@axe-core/playwright';

import { test, expect } from './support/fixtures';

/**
 * axe 无障碍自动回归（兑现 ADR-0022 递延）。
 * 真实浏览器引擎跑 axe-core，覆盖 jsdom 测不到的 ARIA 角色关系/颜色对比/键盘可达。
 * 验收口径（卡面）：零 critical 违规；serious 一并纳入硬门禁，minor/moderate 仅记录。
 */
test.describe('axe 无障碍回归', () => {
  test('会话工作区无 critical/serious 违规', async ({ page }) => {
    await page.goto('/');
    // 等首屏会话与对话工作区挂载完成再扫，避免骨架屏的瞬时 aria-busy 误报。
    await expect(page.getByRole('navigation', { name: 'Primary navigation' })).toBeVisible();
    await expect(page.getByLabel('Chat message input')).toBeVisible();

    const results = await new AxeBuilder({ page })
      .withTags(['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa'])
      .analyze();

    const blocking = results.violations.filter(
      (v) => v.impact === 'critical' || v.impact === 'serious'
    );
    expect(blocking, formatViolations(blocking)).toEqual([]);
  });

  test('设置页无 critical/serious 违规', async ({ page }) => {
    await page.goto('/#/providers');
    await expect(page.getByRole('heading', { name: 'Model provider settings' })).toBeVisible();

    const results = await new AxeBuilder({ page })
      .withTags(['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa'])
      .analyze();

    const blocking = results.violations.filter(
      (v) => v.impact === 'critical' || v.impact === 'serious'
    );
    expect(blocking, formatViolations(blocking)).toEqual([]);
  });

  test('多 agent 看板无 critical/serious 违规', async ({ page }) => {
    await page.goto('/#/board');
    // 空态标题可见即证明 BoardPanel 已挂载（非 ComingSoon 占位）。
    await expect(page.getByRole('heading', { name: 'Multi-agent board' })).toBeVisible();
    await expect(page.getByText('No agent run yet')).toBeVisible();

    const results = await new AxeBuilder({ page })
      .withTags(['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa'])
      .analyze();

    const blocking = results.violations.filter(
      (v) => v.impact === 'critical' || v.impact === 'serious'
    );
    expect(blocking, formatViolations(blocking)).toEqual([]);
  });
});

function formatViolations(
  violations: Array<{
    id: string;
    impact?: string | null;
    help: string;
    nodes: Array<{ html: string }>;
  }>
): string {
  if (violations.length === 0) return '';
  return violations
    .map((v) => `${v.impact} ${v.id}: ${v.help} @ ${v.nodes[0]?.html ?? 'n/a'}`)
    .join('\n');
}
