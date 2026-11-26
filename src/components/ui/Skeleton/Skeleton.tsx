// SPDX-License-Identifier: MIT

// E2S5 基础组件：Skeleton（loading 态骨架屏）。aria-busy + aria-label 让读屏播报加载中。
// reduced-motion 由 tokens.css 全局把动画时长归零，无需组件内处理。
export interface SkeletonProps {
  width?: string | number;
  height?: string | number;
  /** 形状：块/圆/文本行（文本行用更矮的圆角条）。 */
  shape?: 'block' | 'circle' | 'text';
  label?: string;
  className?: string;
}

export function Skeleton({
  width = '100%',
  height = 14,
  shape = 'block',
  label = '加载中',
  className,
}: SkeletonProps) {
  const classes = ['mk-skeleton', `mk-skeleton--${shape}`];
  if (className) classes.push(className);
  const dims = {
    width: typeof width === 'number' ? `${width}px` : width,
    height: typeof height === 'number' ? `${height}px` : height,
  };
  return (
    <div
      className={classes.join(' ')}
      style={dims}
      role="status"
      aria-busy="true"
      aria-label={label}
    />
  );
}

/** 多行文本骨架的便捷组合。 */
export function SkeletonText({ lines = 3 }: { lines?: number }) {
  return (
    <div className="mk-skeleton-text">
      {Array.from({ length: lines }, (_, i) => (
        <Skeleton key={i} shape="text" width={i === lines - 1 ? '70%' : '100%'} />
      ))}
    </div>
  );
}
