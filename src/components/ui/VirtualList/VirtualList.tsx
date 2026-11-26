// SPDX-License-Identifier: MIT

// M1S13：定高虚拟列表。容器滚动时只渲染视口附近窗口内的行，外层撑出完整高度，
// 保证滚动条与真实长列表一致。窗口计算抽到 computeVirtualWindow 纯函数便于单测。
import { useEffect, useRef, useState, type ReactNode } from 'react';

import { computeVirtualWindow } from './computeVirtualWindow';
import './VirtualList.css';

export interface VirtualListProps<T> {
  items: T[];
  /** 每行固定高度（px），调用方按设计 token 估算并在样式中保持一致。 */
  itemHeight: number;
  /** 稳定 key（React 列表复用）。 */
  getItemKey: (item: T, index: number) => string;
  renderItem: (item: T, index: number) => ReactNode;
  /** 视口上下额外预渲染行数，默认 4。 */
  overscan?: number;
  className?: string;
  /** 透传到 role=list 容器的无障碍名称。 */
  ariaLabel?: string;
}

export function VirtualList<T>({
  items,
  itemHeight,
  getItemKey,
  renderItem,
  overscan = 4,
  className,
  ariaLabel,
}: VirtualListProps<T>): React.JSX.Element {
  const scrollRef = useRef<HTMLDivElement>(null);
  const [scrollTop, setScrollTop] = useState(0);
  const [viewportHeight, setViewportHeight] = useState(0);

  // 挂载后测量一次视口高度，并在容器尺寸变化时更新（jsdom 无 ResizeObserver 时安全降级）。
  useEffect(() => {
    const el = scrollRef.current;
    if (!el) return;
    setViewportHeight(el.clientHeight);
    if (typeof ResizeObserver === 'undefined') return;
    const observer = new ResizeObserver((entries) => {
      const entry = entries[0];
      if (entry) setViewportHeight(entry.contentRect.height);
    });
    observer.observe(el);
    return () => observer.disconnect();
  }, []);

  const window = computeVirtualWindow({
    scrollTop,
    viewportHeight,
    itemCount: items.length,
    itemHeight,
    overscan,
  });

  const visibleItems = items.slice(window.startIndex, window.endIndex);
  const classes = ['mk-virtual-list'];
  if (className) classes.push(className);

  return (
    <div
      ref={scrollRef}
      className={classes.join(' ')}
      role="list"
      {...(ariaLabel ? { 'aria-label': ariaLabel } : {})}
      onScroll={(event) => setScrollTop(event.currentTarget.scrollTop)}
    >
      <div className="mk-virtual-list__spacer" style={{ height: window.totalHeight }}>
        <div
          className="mk-virtual-list__window"
          style={{ transform: `translateY(${window.offsetY}px)` }}
        >
          {visibleItems.map((item, offset) => {
            const index = window.startIndex + offset;
            return (
              <div
                key={getItemKey(item, index)}
                role="listitem"
                className="mk-virtual-list__item"
                style={{ height: itemHeight }}
              >
                {renderItem(item, index)}
              </div>
            );
          })}
        </div>
      </div>
    </div>
  );
}
