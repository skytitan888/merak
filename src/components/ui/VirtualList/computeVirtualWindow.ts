// SPDX-License-Identifier: MIT

// M1S13：定高虚拟列表的窗口计算（纯函数，无 DOM 依赖，jsdom 可直接单测）。
// 只渲染视口附近 [startIndex, endIndex) 的行，用总高占位 + 偏移保证滚动条与真实长列表一致。

export interface VirtualWindowInput {
  /** 容器当前 scrollTop。 */
  scrollTop: number;
  /** 视口可见高度（clientHeight）。 */
  viewportHeight: number;
  /** 数据总行数。 */
  itemCount: number;
  /** 每行固定高度（px）。 */
  itemHeight: number;
  /** 视口上下额外预渲染行数，避免快速滚动露白。 */
  overscan: number;
}

export interface VirtualWindow {
  /** 首个渲染行（含 overscan，已 clamp 到 0）。 */
  startIndex: number;
  /** 末行后一位（exclusive，已 clamp 到 itemCount）。 */
  endIndex: number;
  /** 渲染区顶部需偏移的 px（= startIndex * itemHeight）。 */
  offsetY: number;
  /** 完整列表的总高（撑出真实滚动条）。 */
  totalHeight: number;
}

export function computeVirtualWindow(input: VirtualWindowInput): VirtualWindow {
  const { scrollTop, viewportHeight, itemCount, itemHeight, overscan } = input;
  const totalHeight = itemCount * itemHeight;
  if (itemCount === 0 || itemHeight <= 0) {
    return { startIndex: 0, endIndex: 0, offsetY: 0, totalHeight };
  }

  const firstVisible = Math.floor(scrollTop / itemHeight);
  const visibleCount = Math.ceil(viewportHeight / itemHeight);
  const startIndex = Math.max(0, firstVisible - overscan);
  const endIndex = Math.min(itemCount, firstVisible + visibleCount + overscan);
  return {
    startIndex,
    endIndex,
    offsetY: startIndex * itemHeight,
    totalHeight,
  };
}
