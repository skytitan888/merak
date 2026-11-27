// SPDX-License-Identifier: MIT

import { act, render, screen, waitFor } from '@testing-library/react';
import type { ReactNode } from 'react';
import { describe, expect, it } from 'vitest';

import { getTauriCalls, mockTauriCommand } from '../../test/mockTauri';
import { I18nProvider } from '../../lib/i18n';
import type { PendingApproval } from '../../lib/ipc';
import { ApprovalCenter } from './ApprovalCenter';

function renderWithI18n(ui: ReactNode): ReturnType<typeof render> {
  return render(<I18nProvider>{ui}</I18nProvider>);
}

function pending(
  requestId: string,
  action: string,
  target: string,
  serverId = 'fs',
  tool = 'delete_file'
): PendingApproval {
  return { requestId, action, target, sessionId: 's1', serverId, tool };
}

describe('ApprovalCenter（IPC 替身驱动的全局审批）', () => {
  it('无待决时不渲染弹窗', async () => {
    mockTauriCommand('list_pending_approvals', (): PendingApproval[] => []);
    const { container } = renderWithI18n(<ApprovalCenter />);
    await waitFor(() => expect(container).toBeEmptyDOMElement());
  });

  it('有待决时弹窗，允许后下推 allow 并刷新到下一个（FIFO）', async () => {
    let current: PendingApproval[] = [
      pending('approval-1', 'delete', 'mcp.fs.delete_file'),
      pending('approval-2', 'payment', 'mcp.bill.charge', 'bill', 'charge'),
    ];
    mockTauriCommand('list_pending_approvals', () => current);
    mockTauriCommand('submit_approval_decision', () => null);

    renderWithI18n(<ApprovalCenter />);

    // 队首先弹出（approval-1），第二个等待。
    await waitFor(() => expect(screen.getByRole('dialog')).toBeInTheDocument());
    expect(screen.getByText('approval-1')).toBeInTheDocument();
    expect(screen.queryByText('approval-2')).not.toBeInTheDocument();

    // 模拟后端 resolve 移除队首后下一次重拉的权威视图。
    current = [pending('approval-2', 'payment', 'mcp.bill.charge', 'bill', 'charge')];
    act(() => {
      screen.getByRole('button', { name: 'Allow' }).click();
    });

    expect(getTauriCalls('submit_approval_decision')[0]?.args).toEqual({
      requestId: 'approval-1',
      decision: 'allow',
    });
    await waitFor(() => expect(screen.getByText('approval-2')).toBeInTheDocument());
  });

  it('拒绝下推 deny 裁决', async () => {
    mockTauriCommand('list_pending_approvals', (): PendingApproval[] => [
      pending('approval-9', 'commit', 'mcp.git.commit', 'git', 'commit'),
    ]);
    mockTauriCommand('submit_approval_decision', () => null);

    renderWithI18n(<ApprovalCenter />);
    await waitFor(() => expect(screen.getByRole('dialog')).toBeInTheDocument());

    act(() => {
      screen.getByRole('button', { name: 'Deny' }).click();
    });

    // 等待 resolve→refresh 的异步链与其中的 setState 全部刷完，避免 act 警告。
    await waitFor(() => expect(getTauriCalls('submit_approval_decision')).toHaveLength(1));
    expect(getTauriCalls('submit_approval_decision')[0]?.args).toEqual({
      requestId: 'approval-9',
      decision: 'deny',
    });
  });

  it('非硬暂停动作「始终允许」：先 grant 再 submit allow', async () => {
    mockTauriCommand('list_pending_approvals', (): PendingApproval[] => [
      // tool_call 不在四动作硬暂停集合内，「始终允许」可点。
      pending('approval-3', 'tool_call', 'mcp.fs.list_dir', 'fs', 'list_dir'),
    ]);
    mockTauriCommand('grant_trusted_tool', () => null);
    mockTauriCommand('submit_approval_decision', () => null);

    renderWithI18n(<ApprovalCenter />);
    await waitFor(() => expect(screen.getByRole('dialog')).toBeInTheDocument());

    act(() => {
      screen.getByRole('button', { name: 'Always allow' }).click();
    });

    // 先写授权（精确 server/tool 坐标），再按 allow 放行本次调用。
    await waitFor(() => expect(getTauriCalls('grant_trusted_tool')).toHaveLength(1));
    expect(getTauriCalls('grant_trusted_tool')[0]?.args).toEqual({
      serverId: 'fs',
      tool: 'list_dir',
    });
    await waitFor(() => expect(getTauriCalls('submit_approval_decision')).toHaveLength(1));
    expect(getTauriCalls('submit_approval_decision')[0]?.args).toEqual({
      requestId: 'approval-3',
      decision: 'allow',
    });
  });

  it('grant 失败时不提交裁决，弹窗保持打开', async () => {
    mockTauriCommand('list_pending_approvals', (): PendingApproval[] => [
      pending('approval-4', 'tool_call', 'mcp.fs.list_dir', 'fs', 'list_dir'),
    ]);
    mockTauriCommand('grant_trusted_tool', () => {
      throw new Error('config.io_error: disk full');
    });

    renderWithI18n(<ApprovalCenter />);
    await waitFor(() => expect(screen.getByRole('dialog')).toBeInTheDocument());

    act(() => {
      screen.getByRole('button', { name: 'Always allow' }).click();
    });

    await waitFor(() => expect(getTauriCalls('grant_trusted_tool')).toHaveLength(1));
    // 授权失败：不调用裁决命令，弹窗仍在，错误以 role=alert 展示。
    expect(getTauriCalls('submit_approval_decision')).toHaveLength(0);
    expect(screen.getByRole('dialog')).toBeInTheDocument();
    expect(screen.getByRole('alert')).toBeInTheDocument();
  });
});
