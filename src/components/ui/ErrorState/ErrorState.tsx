// SPDX-License-Identifier: MIT

// E2S5 基础组件：ErrorState（错误态）。含标题、可诊断信息（错误码）、重试与复制按钮。
// 对齐 DESIGN.md：error = 可重试 + 诊断复制；错误色只作强调，语义同时由文字与图标承载。
import type { ReactNode } from 'react';

export interface ErrorStateProps {
  title?: string;
  /** 用户可读的错误说明。 */
  message?: string;
  /** 技术诊断（错误码/堆栈摘要），放进 <code> 供复制，不默认全量展示。 */
  diagnostic?: string;
  onRetry?: () => void;
  retryLabel?: string;
  /** 自定义额外动作。 */
  action?: ReactNode;
  className?: string;
}

export function ErrorState({
  title = '出了点问题',
  message,
  diagnostic,
  onRetry,
  retryLabel = '重试',
  action,
  className,
}: ErrorStateProps) {
  const classes = ['mk-error-state'];
  if (className) classes.push(className);

  const copyDiagnostic = () => {
    if (!diagnostic) return;
    // 包成 void 处理器：onClick 期望同步返回，避免 no-misused-promises。
    void navigator.clipboard.writeText(diagnostic).catch(() => {
      // 剪贴板不可用（非 Tauri/无权限）时静默降级，不阻断错误页。
    });
  };

  return (
    <div className={classes.join(' ')} role="alert">
      <div className="mk-error-state__icon" aria-hidden="true">
        !
      </div>
      <h3 className="mk-error-state__title">{title}</h3>
      {message ? <p className="mk-error-state__desc">{message}</p> : null}
      {diagnostic ? (
        <pre className="mk-error-state__diagnostic">
          <code>{diagnostic}</code>
        </pre>
      ) : null}
      <div className="mk-error-state__actions">
        {onRetry ? (
          <button type="button" className="mk-btn mk-btn--secondary mk-btn--sm" onClick={onRetry}>
            {retryLabel}
          </button>
        ) : null}
        {diagnostic ? (
          <button
            type="button"
            className="mk-btn mk-btn--ghost mk-btn--sm"
            onClick={copyDiagnostic}
          >
            复制诊断信息
          </button>
        ) : null}
        {action}
      </div>
    </div>
  );
}
