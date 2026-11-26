// SPDX-License-Identifier: MIT

// M1S13：Tooltip 碰撞翻转的纯定位决策（无 DOM 依赖，便于在 jsdom 单测）。
// 默认在锚点上方居中；上方空间不足且下方更宽裕时翻到下方，避免气泡被视口顶部裁切。

export type TooltipPlacement = 'top' | 'bottom';

export interface PlacementInput {
  /** 锚点元素的视口相对矩形。 */
  anchorTop: number;
  anchorBottom: number;
  /** 气泡自身高度（含与锚点的间距由调用方计入）。 */
  bubbleHeight: number;
  /** 视口高度（window.innerHeight）。 */
  viewportHeight: number;
  /** 气泡与锚点之间的间距。 */
  gap: number;
}

/**
 * 计算气泡应落在锚点上方还是下方。
 * 仅当当前上方放不下、且下方确实更宽裕时才翻转，避免无意义抖动。
 */
export function computeTooltipPlacement(input: PlacementInput): TooltipPlacement {
  const { anchorTop, anchorBottom, bubbleHeight, viewportHeight, gap } = input;
  const required = bubbleHeight + gap;
  const spaceAbove = anchorTop;
  const spaceBelow = viewportHeight - anchorBottom;
  if (spaceAbove < required && spaceBelow > spaceAbove) {
    return 'bottom';
  }
  return 'top';
}
