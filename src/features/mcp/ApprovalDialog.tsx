/**
 * 分级审批硬暂停弹窗（M1S11，F3 前端）。
 *
 * 硬暂停语义：dismissible=false 使 Esc、遮罩点击、右上角 × 全部失效，用户必须在
 * 允许/拒绝之间显式裁决，无法绕过。Modal 自身只保证打开时焦点移入与 role=dialog，
 * 焦点陷阱（Tab/Shift+Tab 循环）在本组件内补全（M1S13 可再上移到通用 Modal）。
 *
 * 「始终允许」需要把规则持久化到策略存储，属 M1S15；当前 PolicyDecision 仅 allow/ask/deny
 * 三态，故该按钮渲染为禁用占位并注明，避免给出无法兑现的交互。
 */
import { useEffect } from 'react';

import { Badge, Button, Modal } from '../../components/ui';
import type { PendingApproval, PolicyDecision } from '../../lib/ipc';
import { approvalActionLabel, approvalActionTone } from './approvalLabels';
import './approval.css';

export interface ApprovalDialogProps {
  /** 当前待裁决请求（null 时不渲染弹窗）。 */
  approval: PendingApproval | null;
  /** 该请求是否正在提交裁决（按钮进入 loading/禁用）。 */
  busy: boolean;
  /** 最近一次裁决失败的可诊断文案（null 不展示）。 */
  error: string | null;
  /** 提交人工裁决；允许/拒绝映射到后端三态中的 allow/deny。 */
  onResolve: (decision: PolicyDecision) => void;
}

/**
 * 在打开期间把 Tab 焦点限制在整个 dialog（含 Modal footer 按钮）内循环。
 * 容器按 role=dialog 查询而非 body ref，确保 footer 中的裁决按钮也纳入陷阱；
 * 可见性用 hidden/aria-hidden 判断（jsdom 不做布局，offsetParent 恒为 null 不可靠）。
 */
function useFocusTrap(active: boolean): void {
  useEffect(() => {
    if (!active) return;
    const onKeyDown = (event: KeyboardEvent): void => {
      if (event.key !== 'Tab') return;
      const panel = document.querySelector<HTMLElement>('[role="dialog"]');
      if (!panel) return;
      const focusables = Array.from(
        panel.querySelectorAll<HTMLElement>(
          'button:not([disabled]), [href], input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])'
        )
      ).filter((el) => !el.hasAttribute('hidden') && el.closest('[aria-hidden="true"]') === null);
      if (focusables.length === 0) {
        event.preventDefault();
        return;
      }
      const first = focusables[0];
      const last = focusables[focusables.length - 1];
      if (!first || !last) return;
      const current = document.activeElement;
      if (event.shiftKey && (current === first || !panel.contains(current))) {
        event.preventDefault();
        last.focus();
      } else if (!event.shiftKey && current === last) {
        event.preventDefault();
        first.focus();
      }
    };
    document.addEventListener('keydown', onKeyDown, true);
    return () => document.removeEventListener('keydown', onKeyDown, true);
  }, [active]);
}

export function ApprovalDialog({
  approval,
  busy,
  error,
  onResolve,
}: ApprovalDialogProps): React.JSX.Element | null {
  const open = approval !== null;
  useFocusTrap(open);

  if (!approval) return null;

  return (
    <Modal
      open
      dismissible={false}
      onClose={() => undefined}
      title="需要人工审批的敏感操作"
      footer={
        <div className="mk-approval__actions">
          <Button
            variant="danger"
            loading={busy}
            loadingLabel="提交中…"
            onClick={() => onResolve('deny')}
          >
            拒绝
          </Button>
          <Button
            variant="secondary"
            disabled
            title="规则持久化在 M1S15 落地后开放"
            aria-describedby="mk-approval-always-hint"
          >
            始终允许
          </Button>
          <Button
            variant="primary"
            loading={busy}
            loadingLabel="提交中…"
            onClick={() => onResolve('allow')}
          >
            允许
          </Button>
        </div>
      }
    >
      <div className="mk-approval" data-testid="approval-dialog">
        <div className="mk-approval__meta">
          <Badge tone={approvalActionTone(approval.action)} dot>
            {approvalActionLabel(approval.action)}
          </Badge>
          {approval.sessionId ? (
            <span className="mk-approval__session">会话 {approval.sessionId}</span>
          ) : null}
        </div>
        <dl className="mk-approval__fields">
          <div className="mk-approval__row">
            <dt>目标</dt>
            <dd>
              <code className="mk-approval__target">{approval.target}</code>
            </dd>
          </div>
          <div className="mk-approval__row">
            <dt>请求编号</dt>
            <dd>
              <code className="mk-approval__request-id">{approval.requestId}</code>
            </dd>
          </div>
        </dl>
        <p className="mk-approval__consequence" id="mk-approval-consequence">
          拒绝将立即中止本次工具调用，后端记录 <code>mcp.runtime.approval_denied</code>{' '}
          且不执行任何动作； 允许则继续执行。该硬暂停不可被 Esc 或点击遮罩绕过。
        </p>
        <p className="mk-approval__always-hint" id="mk-approval-always-hint">
          「始终允许」依赖策略规则持久化，将在 M1S15 开放；当前请逐次裁决。
        </p>
        {error ? (
          <p className="mk-approval__error" role="alert">
            {error}
          </p>
        ) : null}
      </div>
    </Modal>
  );
}
