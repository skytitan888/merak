// SPDX-License-Identifier: MIT

import { fireEvent, render, screen } from '@testing-library/react';
import type { ReactNode } from 'react';
import { describe, expect, it, vi } from 'vitest';

import { I18nProvider } from '../../lib/i18n';
import type { PendingApproval } from '../../lib/ipc';
import { ApprovalDialog } from './ApprovalDialog';

function renderWithI18n(ui: ReactNode): ReturnType<typeof render> {
  return render(<I18nProvider>{ui}</I18nProvider>);
}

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
    const { container } = renderWithI18n(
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
    renderWithI18n(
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
    expect(screen.getByText('Delete')).toBeInTheDocument();
    expect(screen.getByText('mcp.fs.delete_file')).toBeInTheDocument();
    expect(screen.getByText('approval-7')).toBeInTheDocument();
  });

  it('允许/拒绝按钮分别下推 allow/deny 裁决', () => {
    const onResolve = vi.fn();
    renderWithI18n(
      <ApprovalDialog
        approval={approval()}
        busy={false}
        grantBusy={false}
        error={null}
        onResolve={onResolve}
        onGrantAlways={() => undefined}
      />
    );

    fireEvent.click(screen.getByRole('button', { name: 'Allow' }));
    expect(onResolve).toHaveBeenCalledWith('allow');

    fireEvent.click(screen.getByRole('button', { name: 'Deny' }));
    expect(onResolve).toHaveBeenCalledWith('deny');
  });

  it('Esc 与遮罩点击都不能绕过硬暂停，且无可用关闭按钮', () => {
    const onResolve = vi.fn();
    renderWithI18n(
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

    // 右上角关闭按钮存在但禁用（aria-label 来自 Modal 内部 i18n，英文 locale 断言）。
    const close = screen.getByRole('button', { name: 'Close dialog' });
    expect(close).toBeDisabled();
    expect(onResolve).not.toHaveBeenCalled();
  });

  it('硬暂停动作的「始终允许」禁用（授权不可绕过四动作）', () => {
    renderWithI18n(
      <ApprovalDialog
        approval={approval()}
        busy={false}
        grantBusy={false}
        error={null}
        onResolve={() => undefined}
        onGrantAlways={() => undefined}
      />
    );
    expect(screen.getByRole('button', { name: 'Always allow' })).toBeDisabled();
  });

  it('非硬暂停动作的「始终允许」可点击并触发 onGrantAlways', () => {
    const onGrantAlways = vi.fn();
    renderWithI18n(
      <ApprovalDialog
        approval={nonSensitive}
        busy={false}
        grantBusy={false}
        error={null}
        onResolve={() => undefined}
        onGrantAlways={onGrantAlways}
      />
    );
    const always = screen.getByRole('button', { name: 'Always allow' });
    expect(always).toBeEnabled();
    fireEvent.click(always);
    expect(onGrantAlways).toHaveBeenCalledTimes(1);
  });

  it('grantBusy 时「始终允许」进入授权加载态', () => {
    renderWithI18n(
      <ApprovalDialog
        approval={nonSensitive}
        busy={false}
        grantBusy
        error={null}
        onResolve={() => undefined}
        onGrantAlways={() => undefined}
      />
    );
    const granting = screen.getByRole('button', { name: 'Granting…' });
    expect(granting).toBeDisabled();
    expect(granting).toHaveAttribute('aria-busy', 'true');
  });

  it('busy 时裁决按钮进入加载禁用态', () => {
    renderWithI18n(
      <ApprovalDialog
        approval={approval()}
        busy
        grantBusy={false}
        error={null}
        onResolve={() => undefined}
        onGrantAlways={() => undefined}
      />
    );
    // 加载态下两个裁决按钮的 accessible name 都换成 loadingLabel（Submitting…）并禁用。
    const loadingButtons = screen.getAllByRole('button', { name: 'Submitting…' });
    expect(loadingButtons).toHaveLength(2);
    for (const button of loadingButtons) {
      expect(button).toBeDisabled();
      expect(button).toHaveAttribute('aria-busy', 'true');
    }
  });

  it('错误文案以 role=alert 展示', () => {
    renderWithI18n(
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
    renderWithI18n(
      <ApprovalDialog
        approval={approval()}
        busy={false}
        grantBusy={false}
        error={null}
        onResolve={() => undefined}
        onGrantAlways={() => undefined}
      />
    );
    const deny = screen.getByRole('button', { name: 'Deny' });
    const allow = screen.getByRole('button', { name: 'Allow' });

    allow.focus();
    expect(document.activeElement).toBe(allow);
    // 捕获阶段 Tab（无 shift）：末元素 → 首元素循环。
    fireEvent.keyDown(document, { key: 'Tab', bubbles: true, cancelable: true });
    expect(document.activeElement).toBe(deny);
  });
});
