// SPDX-License-Identifier: MIT

/**
 * 基础开关组件（M1S31 起用于隐私合规开关，自研零依赖）。
 *
 * 采用 WAI-ARIA `switch` 角色（role="switch" + aria-checked），键盘随原生 button：
 * Space/Enter 触发，焦点可见走全局 :focus-visible。颜色/尺寸只引用 design token，
 * 状态不只靠颜色表达（开关内圆点位移 + aria-checked 双表义，对齐 WCAG 1.4.1）。
 */
export interface ToggleProps {
  /** 当前开关态。 */
  checked: boolean;
  /** 状态变化回调（键盘/点击同源）。 */
  onChange: (next: boolean) => void;
  /** 无障碍名（必填，读屏据此识别开关用途）。 */
  ariaLabel: string;
  /** 禁用态（加载/非 Tauri 时用）。 */
  disabled?: boolean;
  /** 可选附加 class。 */
  className?: string;
  /** 可选描述 id（aria-describedby），用于长说明关联。 */
  describedBy?: string;
}

export function Toggle({
  checked,
  onChange,
  ariaLabel,
  disabled = false,
  className,
  describedBy,
}: ToggleProps): React.JSX.Element {
  const classes = ['mk-toggle', checked ? 'mk-toggle--on' : 'mk-toggle--off'];
  if (disabled) classes.push('mk-toggle--disabled');
  if (className) classes.push(className);

  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={ariaLabel}
      {...(describedBy ? { 'aria-describedby': describedBy } : {})}
      className={classes.join(' ')}
      disabled={disabled}
      onClick={() => onChange(!checked)}
    >
      <span className="mk-toggle__thumb" aria-hidden="true" />
    </button>
  );
}
