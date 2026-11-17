// E2S5 基础组件：Tooltip。hover 与键盘 focus 都触发（CSS 控制显隐），role="tooltip"。
// 复杂定位（碰撞检测/翻转）留 M1；M0 用固定上方居中 + z-tooltip。
import type { ReactNode } from 'react';

export interface TooltipProps {
  content: ReactNode;
  children: ReactNode;
  /** 自定义标签 class，不影响语义。 */
  className?: string;
}

export function Tooltip({ content, children, className }: TooltipProps) {
  const classes = ['mk-tooltip__wrap'];
  if (className) classes.push(className);
  return (
    <span className={classes.join(' ')}>
      {children}
      <span className="mk-tooltip__bubble" role="tooltip">
        {content}
      </span>
    </span>
  );
}
