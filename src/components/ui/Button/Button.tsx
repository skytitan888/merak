// SPDX-License-Identifier: MIT

// E2S5 基础组件：Button。五态通过 props 显式表达（default/loading/disabled 为主，
// success/error 走 variant；empty 不属于按钮，由 EmptyState 组件承载）。
// 颜色/间距/圆角只引用 design token，禁止硬编码（DESIGN.md Components 纪律）。
import type { ButtonHTMLAttributes, ReactNode } from 'react';

export type ButtonVariant = 'primary' | 'secondary' | 'tertiary' | 'danger' | 'success' | 'ghost';
export type ButtonSize = 'sm' | 'md';

export interface ButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: ButtonVariant;
  size?: ButtonSize;
  /** 加载态：显示骨架点并禁用交互，aria-busy 暴露给读屏。 */
  loading?: boolean;
  /** 加载时替换默认 spinner 的可读文案（读屏优先读它）。 */
  loadingLabel?: string;
  /** 图标类内容放在文字前，loading 时自动隐藏。 */
  icon?: ReactNode;
}

export function Button({
  variant = 'primary',
  size = 'md',
  loading = false,
  loadingLabel,
  icon,
  disabled,
  className,
  children,
  type = 'button',
  ...rest
}: ButtonProps) {
  const classes = ['mk-btn', `mk-btn--${variant}`, `mk-btn--${size}`];
  if (loading) classes.push('mk-btn--loading');
  if (className) classes.push(className);

  return (
    <button
      type={type}
      className={classes.join(' ')}
      disabled={disabled ? true : loading}
      aria-busy={loading || undefined}
      {...rest}
    >
      {loading ? (
        <span className="mk-btn__spinner" aria-hidden="true" />
      ) : icon ? (
        <span className="mk-btn__icon" aria-hidden="true">
          {icon}
        </span>
      ) : null}
      <span className="mk-btn__label">{loading && loadingLabel ? loadingLabel : children}</span>
    </button>
  );
}
