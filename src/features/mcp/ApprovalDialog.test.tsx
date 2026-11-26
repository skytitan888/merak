// SPDX-License-Identifier: MIT

import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';

import type { PendingApproval } from '../../lib/ipc';
import { ApprovalDialog } from './ApprovalDialog';

function approval(overrides: Partial<PendingApproval> = {}): PendingApproval {
  return {
    requestId: 'approval-7',
    action: 'delete',
    target: 'mcp.fs.delete_file',
    sessionId: 's1',
    serverId: 'fs',
    tool: 'delete_file',
    ...overrides,
  };
}

// 非硬暂停动作（不在 payment/send_message/delete/commit 四者内）。
const nonSensitive: PendingApproval = approval({ action: 'tool_call', target: 'mcp.fs.list_dir' });

describe('ApprovalDialog（硬暂停弹窗）', () => {
  it('approval 为 null 时不渲染', () => {
    const { container } = render(
      <ApprovalDialog
        approval={null}
        busy={false}
        grantBusy={false}
        error={null}
        onResolve={() => undefined}
        onGrantAlways={() => undefined}
      />
    );
    expect(container).toBeEmptyDOMElement();
  });

  it('渲染 dialog 语义与动作/目标/编号', () => {
    render(
      <ApprovalDialog
        approval={approval()}
        busy={false}
        grantBusy={false}
        error={null}
        onResolve={() => undefined}
        onGrantAlways={() => undefined}
      />
    );
    const dialog = screen.getByRole('dialog');
    expect(dialog).toHaveAttribute('aria-modal', 'true');
    expect(dialog).toHaveAttribute('aria-labelledby');
    expect(screen.getByText('删除')).toBeInTheDocument();
    expect(screen.getByText('mcp.fs.delete_file')).toBeInTheDocument();
    expect(screen.getByText('approval-7')).toBeInTheDocument();
  });

  it('允许/拒绝按钮分别下推 allow/deny 裁决', () => {
    const onResolve = vi.fn();
    render(
      <ApprovalDialog
        approval={approval()}
        busy={false}
        grantBusy={false}
        error={null}
        onResolve={onResolve}
        onGrantAlways={() => undefined}
      />
    );

    fireEvent.click(screen.getByRole('button', { name: '允许' }));
    expect(onResolve).toHaveBeenCalledWith('allow');

    fireEvent.click(screen.getByRole('button', { name: '拒绝' }));
    expect(onResolve).toHaveBeenCalledWith('deny');
  });

  it('Esc 与遮罩点击都不能绕过硬暂停，且无可用关闭按钮', () => {
    const onResolve = vi.fn();
    render(
      <ApprovalDialog
        approval={approval()}
        busy={false}
        grantBusy={false}
        error={null}
        onResolve={onResolve}
        onGrantAlways={() => undefined}
      />
    );

    // Esc：Modal 在 dismissible=false 时不触发 onClose，弹窗仍在。
    fireEvent.keyDown(document, { key: 'Escape' });
    expect(screen.getByRole('dialog')).toBeInTheDocument();

    // 遮罩 mousedown：同样不关闭。
    const overlay = document.querySelector('.mk-modal__overlay');
    expect(overlay).not.toBeNull();
    fireEvent.mouseDown(overlay!);
    expect(screen.getByRole('dialog')).toBeInTheDocument();

    // 右上角关闭按钮存在但禁用。
    const close = screen.getByRole('button', { name: '关闭对话框' });
    expect(close).toBeDisabled();
    expect(onResolve).not.toHaveBeenCalled();
  });

  it('硬暂停动作的「始终允许」禁用（授权不可绕过四动作）', () => {
    render(
      <ApprovalDialog
        approval={approval()}
        busy={false}
        grantBusy={false}
        error={null}
        onResolve={() => undefined}
        onGrantAlways={() => undefined}
      />
    );
    expect(screen.getByRole('button', { name: '始终允许' })).toBeDisabled();
  });

  it('非硬暂停动作的「始终允许」可点击并触发 onGrantAlways', () => {
    const onGrantAlways = vi.fn();
    render(
      <ApprovalDialog
        approval={nonSensitive}
        busy={false}
        grantBusy={false}
        error={null}
        onResolve={() => undefined}
        onGrantAlways={onGrantAlways}
      />
    );
    const always = screen.getByRole('button', { name: '始终允许' });
    expect(always).toBeEnabled();
    fireEvent.click(always);
    expect(onGrantAlways).toHaveBeenCalledTimes(1);
  });

  it('grantBusy 时「始终允许」进入授权加载态', () => {
    render(
      <ApprovalDialog
        approval={nonSensitive}
        busy={false}
        grantBusy
        error={null}
        onResolve={() => undefined}
        onGrantAlways={() => undefined}
      />
    );
    const granting = screen.getByRole('button', { name: '授权中…' });
    expect(granting).toBeDisabled();
    expect(granting).toHaveAttribute('aria-busy', 'true');
  });

  it('busy 时裁决按钮进入加载禁用态', () => {
    render(
      <ApprovalDialog
        approval={approval()}
        busy
        grantBusy={false}
        error={null}
        onResolve={() => undefined}
        onGrantAlways={() => undefined}
      />
    );
    // 加载态下两个裁决按钮的 accessible name 都换成 loadingLabel「提交中…」并禁用。
    const loadingButtons = screen.getAllByRole('button', { name: '提交中…' });
    expect(loadingButtons).toHaveLength(2);
    for (const button of loadingButtons) {
      expect(button).toBeDisabled();
      expect(button).toHaveAttribute('aria-busy', 'true');
    }
  });

  it('错误文案以 role=alert 展示', () => {
    render(
      <ApprovalDialog
        approval={approval()}
        busy={false}
        grantBusy={false}
        error="审批请求不存在或已经处理过"
        onResolve={() => undefined}
        onGrantAlways={() => undefined}
      />
    );
    expect(screen.getByRole('alert')).toHaveTextContent('审批请求不存在或已经处理过');
  });

  it('焦点陷阱：在最后一个可聚焦元素按 Tab 回到第一个', () => {
    render(
      <ApprovalDialog
        approval={approval()}
        busy={false}
        grantBusy={false}
        error={null}
        onResolve={() => undefined}
        onGrantAlways={() => undefined}
      />
    );
    const deny = screen.getByRole('button', { name: '拒绝' });
    const allow = screen.getByRole('button', { name: '允许' });

    allow.focus();
    expect(document.activeElement).toBe(allow);
    // 捕获阶段 Tab（无 shift）：末元素 → 首元素循环。
    fireEvent.keyDown(document, { key: 'Tab', bubbles: true, cancelable: true });
    expect(document.activeElement).toBe(deny);
  });
});
