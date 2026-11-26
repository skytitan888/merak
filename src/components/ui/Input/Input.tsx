// SPDX-License-Identifier: MIT

// E2S5 基础组件：Input。受控/非受控皆可，label 与提示文本经 aria-* 与输入框关联。
// 状态：default / disabled / error（红框+提示）/ success（绿框+提示）；loading 由调用方
// 配合 Skeleton 表达，输入框本身不内置 spinner。
import { forwardRef, useId, type InputHTMLAttributes, type ReactNode } from 'react';

export interface InputProps extends InputHTMLAttributes<HTMLInputElement> {
  label?: string;
  /** 错误态文案：非空即进入 error 外观并接 aria-describedby/aria-invalid。 */
  error?: string;
  /** 成功态文案（与 error 互斥，error 优先）。 */
  hint?: string;
  /** 输入框左侧内嵌图标（如搜索），纯装饰。 */
  leadingIcon?: ReactNode;
}

export const Input = forwardRef<HTMLInputElement, InputProps>(function Input(
  { label, error, hint, leadingIcon, className, id, disabled, ...rest },
  ref
) {
  const autoId = useId();
  const inputId = id ?? `mk-input-${autoId}`;
  const hintId = `${inputId}-hint`;
  const describedBy = error || hint ? hintId : undefined;

  const classes = ['mk-input__control'];
  if (error) classes.push('mk-input__control--error');
  else if (hint) classes.push('mk-input__control--success');
  if (leadingIcon) classes.push('mk-input__control--with-icon');
  if (className) classes.push(className);

  return (
    <div className={`mk-input${disabled ? ' mk-input--disabled' : ''}`}>
      {label ? (
        <label className="mk-input__label" htmlFor={inputId}>
          {label}
        </label>
      ) : null}
      <div className="mk-input__wrapper">
        {leadingIcon ? (
          <span className="mk-input__icon" aria-hidden="true">
            {leadingIcon}
          </span>
        ) : null}
        <input
          ref={ref}
          id={inputId}
          className={classes.join(' ')}
          disabled={disabled}
          aria-invalid={error ? true : undefined}
          aria-describedby={describedBy}
          {...rest}
        />
      </div>
      {error || hint ? (
        <p
          id={hintId}
          className={
            error ? 'mk-input__msg mk-input__msg--error' : 'mk-input__msg mk-input__msg--hint'
          }
        >
          {error ?? hint}
        </p>
      ) : null}
    </div>
  );
});
