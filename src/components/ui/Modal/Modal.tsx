// SPDX-License-Identifier: MIT

// E2S5 基础组件：Modal。受控开关，Esc 关闭、点遮罩关闭、role=dialog + aria-modal。
// M1S13：焦点陷阱（Tab/Shift+Tab 循环、打开移入/关闭还原焦点）内建进 Modal，
// 经共享 useFocusTrap 实现，业务弹窗（如审批硬暂停）不再各自补陷阱。
import { useEffect, useId, useRef, type ReactNode } from 'react';

import { useI18n } from '../../../lib/i18n';
import { useFocusTrap } from './useFocusTrap';

export interface ModalProps {
  open: boolean;
  onClose: () => void;
  title: string;
  children: ReactNode;
  /** 底部操作区（通常放 Button）。 */
  footer?: ReactNode;
  /** 禁用遮罩点击与 Esc 关闭（审批/破坏性确认场景）。 */
  dismissible?: boolean;
}

export function Modal({ open, onClose, title, children, footer, dismissible = true }: ModalProps) {
  const { t } = useI18n();
  const titleId = useId();
  const panelRef = useRef<HTMLDivElement>(null);

  // Esc 关闭（dismissible=false 时失效）；焦点移入/循环/还原由 useFocusTrap 负责。
  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape' && dismissible) onClose();
    };
    document.addEventListener('keydown', onKey);
    return () => document.removeEventListener('keydown', onKey);
  }, [open, dismissible, onClose]);

  useFocusTrap(open, panelRef);

  if (!open) return null;

  return (
    <div
      className="mk-modal__overlay"
      onMouseDown={(e) => {
        if (dismissible && e.target === e.currentTarget) onClose();
      }}
    >
      <div
        ref={panelRef}
        className="mk-modal__panel"
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        tabIndex={-1}
      >
        <header className="mk-modal__header">
          <h2 className="mk-modal__title" id={titleId}>
            {title}
          </h2>
          <button
            type="button"
            className="mk-modal__close"
            onClick={onClose}
            aria-label={t('common.closeDialog')}
            disabled={!dismissible}
          >
            ×
          </button>
        </header>
        <div className="mk-modal__body">{children}</div>
        {footer ? <footer className="mk-modal__footer">{footer}</footer> : null}
      </div>
    </div>
  );
}
