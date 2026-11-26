// SPDX-License-Identifier: MIT

import { describe, expect, it } from 'vitest';

import { computeTooltipPlacement } from './computeTooltipPlacement';

describe('computeTooltipPlacement（视口碰撞翻转）', () => {
  it('上方空间足够时保持默认 top', () => {
    // 锚点顶部 200，气泡 60+间距 8=68，上方 200 > 68。
    expect(
      computeTooltipPlacement({
        anchorTop: 200,
        anchorBottom: 240,
        bubbleHeight: 60,
        viewportHeight: 800,
        gap: 8,
      })
    ).toBe('top');
  });

  it('上方放不下且下方更宽裕时翻到 bottom', () => {
    // 锚点贴近视口顶部：上方 20 < 所需 68；下方 800-60=740 更宽。
    expect(
      computeTooltipPlacement({
        anchorTop: 20,
        anchorBottom: 60,
        bubbleHeight: 60,
        viewportHeight: 800,
        gap: 8,
      })
    ).toBe('bottom');
  });

  it('两边都不够时不翻转（默认 top，避免无意义抖动）', () => {
    // 视口仅 100，锚点占中部：上方 40 < 68，下方 100-60=40 也不大于上方。
    expect(
      computeTooltipPlacement({
        anchorTop: 40,
        anchorBottom: 60,
        bubbleHeight: 60,
        viewportHeight: 100,
        gap: 8,
      })
    ).toBe('top');
  });

  it('上方恰好等于所需高度时视为放得下，保持 top', () => {
    // required=68，spaceAbove 恰好 68（不满足严格小于）。
    expect(
      computeTooltipPlacement({
        anchorTop: 68,
        anchorBottom: 100,
        bubbleHeight: 60,
        viewportHeight: 800,
        gap: 8,
      })
    ).toBe('top');
  });
});
