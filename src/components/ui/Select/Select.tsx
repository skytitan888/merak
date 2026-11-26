// SPDX-License-Identifier: MIT

// E2S5 基础组件：Select。基于原生 <select> 保证键盘与读屏行为，仅做视觉与状态封装。
import { forwardRef, useId, type SelectHTMLAttributes } from 'react';

export interface SelectOption {
  value: string;
  label: string;
  disabled?: boolean;
}

export interface SelectProps extends SelectHTMLAttributes<HTMLSelectElement> {
  label?: string;
  options: SelectOption[];
  error?: string;
  /** 占位提示项（value 固定为空串，作为未选择态）。 */
  placeholder?: string;
}

export const Select = forwardRef<HTMLSelectElement, SelectProps>(function Select(
  { label, options, error, placeholder, className, id, disabled, ...rest },
  ref
) {
  const autoId = useId();
  const selectId = id ?? `mk-select-${autoId}`;
  const msgId = `${selectId}-msg`;

  const classes = ['mk-select__control'];
  if (error) classes.push('mk-select__control--error');
  if (className) classes.push(className);

  return (
    <div className={`mk-select${disabled ? ' mk-select--disabled' : ''}`}>
      {label ? (
        <label className="mk-select__label" htmlFor={selectId}>
          {label}
        </label>
      ) : null}
      <div className="mk-select__wrapper">
        <select
          ref={ref}
          id={selectId}
          className={classes.join(' ')}
          disabled={disabled}
          aria-invalid={error ? true : undefined}
          aria-describedby={error ? msgId : undefined}
          defaultValue=""
          {...rest}
        >
          {placeholder ? (
            <option value="" disabled>
              {placeholder}
            </option>
          ) : null}
          {options.map((opt) => (
            <option key={opt.value} value={opt.value} disabled={opt.disabled}>
              {opt.label}
            </option>
          ))}
        </select>
        <span className="mk-select__chevron" aria-hidden="true" />
      </div>
      {error ? (
        <p id={msgId} className="mk-select__msg mk-select__msg--error">
          {error}
        </p>
      ) : null}
    </div>
  );
});
