// E2S5 基础组件：Modal。受控开关，Esc 关闭、点遮罩关闭、role=dialog + aria-modal。
// 焦点陷阱留 E2S6 无障碍基线 Story 完整实现，M0 先保证打开时焦点移入与基础语义。
import { useEffect, useId, useRef, type ReactNode } from 'react';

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
  const titleId = useId();
  const panelRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape' && dismissible) onClose();
    };
    document.addEventListener('keydown', onKey);
    panelRef.current?.focus();
    return () => document.removeEventListener('keydown', onKey);
  }, [open, dismissible, onClose]);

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
            aria-label="关闭对话框"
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
