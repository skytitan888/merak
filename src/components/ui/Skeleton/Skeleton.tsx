// SPDX-License-Identifier: MIT

// E2S5 基础组件：Skeleton（loading 态骨架屏）。aria-busy + aria-label 让读屏播报加载中。
// reduced-motion 由 tokens.css 全局把动画时长归零，无需组件内处理。
import { useI18n } from '../../../lib/i18n';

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
  label,
  className,
}: SkeletonProps) {
  // 共享组件内部接 i18n：未显式传 label 时走字典默认值，显式 prop 仍可覆盖。
  const { t } = useI18n();
  const resolvedLabel = label ?? t('common.loading');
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
      aria-label={resolvedLabel}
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
