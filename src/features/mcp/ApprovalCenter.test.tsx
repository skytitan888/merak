import { act, render, screen, waitFor } from '@testing-library/react';
import { describe, expect, it } from 'vitest';

import { getTauriCalls, mockTauriCommand } from '../../test/mockTauri';
import type { PendingApproval } from '../../lib/ipc';
import { ApprovalCenter } from './ApprovalCenter';

function pending(requestId: string, action: string, target: string): PendingApproval {
  return { requestId, action, target, sessionId: 's1' };
}

describe('ApprovalCenter（IPC 替身驱动的全局审批）', () => {
  it('无待决时不渲染弹窗', async () => {
    mockTauriCommand('list_pending_approvals', (): PendingApproval[] => []);
    const { container } = render(<ApprovalCenter />);
    await waitFor(() => expect(container).toBeEmptyDOMElement());
  });

  it('有待决时弹窗，允许后下推 allow 并刷新到下一个（FIFO）', async () => {
    let current: PendingApproval[] = [
      pending('approval-1', 'delete', 'mcp.fs.delete_file'),
      pending('approval-2', 'payment', 'mcp.bill.charge'),
    ];
    mockTauriCommand('list_pending_approvals', () => current);
    mockTauriCommand('submit_approval_decision', () => null);

    render(<ApprovalCenter />);

    // 队首先弹出（approval-1），第二个等待。
    await waitFor(() => expect(screen.getByRole('dialog')).toBeInTheDocument());
    expect(screen.getByText('approval-1')).toBeInTheDocument();
    expect(screen.queryByText('approval-2')).not.toBeInTheDocument();

    // 模拟后端 resolve 移除队首后下一次重拉的权威视图。
    current = [pending('approval-2', 'payment', 'mcp.bill.charge')];
    act(() => {
      screen.getByRole('button', { name: '允许' }).click();
    });

    expect(getTauriCalls('submit_approval_decision')[0]?.args).toEqual({
      requestId: 'approval-1',
      decision: 'allow',
    });
    await waitFor(() => expect(screen.getByText('approval-2')).toBeInTheDocument());
  });

  it('拒绝下推 deny 裁决', async () => {
    mockTauriCommand('list_pending_approvals', (): PendingApproval[] => [
      pending('approval-9', 'commit', 'mcp.git.commit'),
    ]);
    mockTauriCommand('submit_approval_decision', () => null);

    render(<ApprovalCenter />);
    await waitFor(() => expect(screen.getByRole('dialog')).toBeInTheDocument());

    act(() => {
      screen.getByRole('button', { name: '拒绝' }).click();
    });

    // 等待 resolve→refresh 的异步链与其中的 setState 全部刷完，避免 act 警告。
    await waitFor(() => expect(getTauriCalls('submit_approval_decision')).toHaveLength(1));
    expect(getTauriCalls('submit_approval_decision')[0]?.args).toEqual({
      requestId: 'approval-9',
      decision: 'deny',
    });
  });
});
