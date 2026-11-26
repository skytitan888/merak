// SPDX-License-Identifier: MIT

// E2S5 基础组件：Badge。语义色调 + 中性/accent；颜色不单独承载信息，文案同时表义。
import type { HTMLAttributes, ReactNode } from 'react';

export type BadgeTone = 'neutral' | 'accent' | 'success' | 'warning' | 'danger' | 'info';

export interface BadgeProps extends HTMLAttributes<HTMLSpanElement> {
  tone?: BadgeTone;
  /** 点标记（纯装饰，信息仍由文字承载）。 */
  dot?: boolean;
  children: ReactNode;
}

export function Badge({ tone = 'neutral', dot = false, className, children, ...rest }: BadgeProps) {
  const classes = ['mk-badge', `mk-badge--${tone}`];
  if (className) classes.push(className);
  return (
    <span className={classes.join(' ')} {...rest}>
      {dot ? <span className="mk-badge__dot" aria-hidden="true" /> : null}
      {children}
    </span>
  );
}
