// SPDX-License-Identifier: MIT

// E2S5 基础组件：Toast + ToastViewport。
// ToastViewport 是全局 aria-live 容器（E2S6 全局 live region 的落点）；Toast 为单条消息。
// 队列/自动消失编排由调用方或后续 Story 负责，本组件只保证语义与五态外观。
import type { ReactNode } from 'react';

import { useI18n } from '../../../lib/i18n';

export type ToastTone = 'info' | 'success' | 'warning' | 'danger';

export interface ToastProps {
  tone?: ToastTone;
  children: ReactNode;
  /** 可选关闭按钮回调；不传则不渲染按钮。 */
  onClose?: () => void;
}

const TONE_TO_ROLE: Record<ToastTone, 'status' | 'alert'> = {
  info: 'status',
  success: 'status',
  warning: 'alert',
  danger: 'alert',
};

export function Toast({ tone = 'info', children, onClose }: ToastProps) {
  const { t } = useI18n();
  return (
    <div className={`mk-toast mk-toast--${tone}`} role={TONE_TO_ROLE[tone]}>
      <span className="mk-toast__content">{children}</span>
      {onClose ? (
        <button
          type="button"
          className="mk-toast__close"
          onClick={onClose}
          aria-label={t('common.closeNotification')}
        >
          ×
        </button>
      ) : null}
    </div>
  );
}

export function ToastViewport({ children }: { children: ReactNode }) {
  return (
    <div className="mk-toast-viewport" aria-live="polite" aria-relevant="additions removals">
      {children}
    </div>
  );
}
