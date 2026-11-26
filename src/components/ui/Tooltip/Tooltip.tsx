// SPDX-License-Identifier: MIT

// E2S5 基础组件：Tooltip。hover 与键盘 focus 都触发，role="tooltip"。
// M1S13：打开前按视口空间做碰撞翻转（上方放不下且下方更宽裕则翻到下方），
// 定位决策抽到 computeTooltipPlacement 纯函数，组件只负责测量与接线。
import { useRef, useState, type ReactNode } from 'react';

import { computeTooltipPlacement, type TooltipPlacement } from './computeTooltipPlacement';

export interface TooltipProps {
  content: ReactNode;
  children: ReactNode;
  /** 自定义标签 class，不影响语义。 */
  className?: string;
}

/** 气泡与锚点的间距，与 CSS 中 bottom/top 的 calc 间距保持一致。 */
const GAP_PX = 8;

export function Tooltip({ content, children, className }: TooltipProps) {
  const wrapRef = useRef<HTMLSpanElement>(null);
  const bubbleRef = useRef<HTMLSpanElement>(null);
  const [placement, setPlacement] = useState<TooltipPlacement>('top');

  // 打开瞬间测量：锚点矩形 + 气泡高度 + 视口高度，决定 top/bottom。
  // jsdom 下几何为 0 时纯函数默认回 top，真实浏览器由布局给出数值。
  const recomputePlacement = (): void => {
    const anchor = wrapRef.current;
    const bubble = bubbleRef.current;
    if (!anchor || !bubble) return;
    const anchorRect = anchor.getBoundingClientRect();
    const next = computeTooltipPlacement({
      anchorTop: anchorRect.top,
      anchorBottom: anchorRect.bottom,
      bubbleHeight: bubble.offsetHeight || bubble.getBoundingClientRect().height,
      viewportHeight: window.innerHeight,
      gap: GAP_PX,
    });
    setPlacement(next);
  };

  const classes = ['mk-tooltip__wrap'];
  if (className) classes.push(className);

  return (
    <span
      ref={wrapRef}
      className={classes.join(' ')}
      onPointerEnter={recomputePlacement}
      onFocus={recomputePlacement}
    >
      {children}
      <span
        ref={bubbleRef}
        className={`mk-tooltip__bubble mk-tooltip__bubble--${placement}`}
        role="tooltip"
        data-placement={placement}
      >
        {content}
      </span>
    </span>
  );
}
