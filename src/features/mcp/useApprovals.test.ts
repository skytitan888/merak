// SPDX-License-Identifier: MIT

import { act, renderHook, waitFor } from '@testing-library/react';
import { describe, expect, it } from 'vitest';

import { emitTauriEvent, getTauriCalls, mockTauriCommand } from '../../test/mockTauri';
import type { PendingApproval } from '../../lib/ipc';
import { useApprovals } from './useApprovals';

function pending(requestId: string, action: string, target: string): PendingApproval {
  return { requestId, action, target, sessionId: 's1', serverId: 'fs', tool: 'delete_file' };
}

describe('useApprovals（审批 IPC 替身驱动）', () => {
  it('首载调用 list_pending_approvals 并进入 ready', async () => {
    mockTauriCommand('list_pending_approvals', (): PendingApproval[] => [
      pending('approval-1', 'delete', 'mcp.fs.delete_file'),
    ]);

    const { result } = renderHook(() => useApprovals());

    await waitFor(() => expect(result.current.state).toBe('ready'));
    expect(result.current.pending).toHaveLength(1);
    expect(result.current.pending[0]?.requestId).toBe('approval-1');
  });

  it('resolve 下推 submit_approval_decision 并在成功后重拉，列表缩短', async () => {
    let current: PendingApproval[] = [pending('approval-2', 'payment', 'mcp.bill.charge')];
    mockTauriCommand('list_pending_approvals', () => current);
    mockTauriCommand('submit_approval_decision', () => null);

    const { result } = renderHook(() => useApprovals());
    await waitFor(() => expect(result.current.state).toBe('ready'));

    await act(async () => {
      const ok = await result.current.resolve('approval-2', 'allow');
      expect(ok).toBe(true);
    });

    // 裁决下推到正确命令与三态参数（蛇形命令名、camelCase 载荷键）。
    const calls = getTauriCalls('submit_approval_decision');
    expect(calls[0]?.args).toEqual({ requestId: 'approval-2', decision: 'allow' });

    // 模拟后端 resolve 移除条目后下一次重拉的权威视图。
    current = [];
    await act(async () => {
      await result.current.refresh();
    });
    await waitFor(() => expect(result.current.pending).toHaveLength(0));
  });

  it('submit 失败时返回 false 并暴露可诊断错误码', async () => {
    mockTauriCommand('list_pending_approvals', (): PendingApproval[] => []);
    // 真实 Error 承载稳定码（对齐 useSessions.test 的 throw new Error 范式；
    // only-throw-error 规则禁止裸对象），describeError 收敛其 message。
    mockTauriCommand('submit_approval_decision', () => {
      throw new Error('approval.unknown_request: request is missing or already resolved');
    });

    const { result } = renderHook(() => useApprovals());
    await waitFor(() => expect(result.current.state).toBe('ready'));

    let ok = true;
    await act(async () => {
      ok = await result.current.resolve('stale', 'deny');
    });

    expect(ok).toBe(false);
    expect(result.current.actionError).toContain('approval.unknown_request');
  });

  it('approvalRequestEvent 事件触发一次重拉收敛权威列表', async () => {
    let listCalls = 0;
    let current: PendingApproval[] = [];
    mockTauriCommand('list_pending_approvals', () => {
      listCalls += 1;
      return current;
    });

    const { result } = renderHook(() => useApprovals());
    await waitFor(() => expect(result.current.state).toBe('ready'));
    const callsAfterLoad = listCalls;

    // 后端发布新的硬暂停请求（频道名取自 bindings makeEvent）。
    current = [pending('approval-3', 'commit', 'mcp.git.commit')];
    act(() => {
      emitTauriEvent('approval-request-event', {
        requestId: 'approval-3',
        action: 'commit',
        target: 'mcp.git.commit',
      });
    });

    await waitFor(() => expect(result.current.pending).toHaveLength(1));
    expect(listCalls).toBeGreaterThan(callsAfterLoad);
    expect(result.current.pending[0]?.action).toBe('commit');
  });

  it('deny 裁决按蛇形命令透传 decision=deny', async () => {
    mockTauriCommand('list_pending_approvals', (): PendingApproval[] => [
      pending('approval-4', 'send_message', 'mcp.mail.send'),
    ]);
    mockTauriCommand('submit_approval_decision', () => null);

    const { result } = renderHook(() => useApprovals());
    await waitFor(() => expect(result.current.state).toBe('ready'));

    await act(async () => {
      await result.current.resolve('approval-4', 'deny');
    });

    expect(getTauriCalls('submit_approval_decision')[0]?.args).toEqual({
      requestId: 'approval-4',
      decision: 'deny',
    });
  });

  it('grantTool 下推 grant_trusted_tool 精确坐标并暴露 grantBusy', async () => {
    mockTauriCommand('list_pending_approvals', (): PendingApproval[] => []);
    mockTauriCommand('grant_trusted_tool', () => null);

    const { result } = renderHook(() => useApprovals());
    await waitFor(() => expect(result.current.state).toBe('ready'));
    expect(result.current.grantBusy).toBe(false);

    let ok = false;
    await act(async () => {
      ok = await result.current.grantTool('fs', 'list_dir');
    });

    expect(ok).toBe(true);
    expect(getTauriCalls('grant_trusted_tool')[0]?.args).toEqual({
      serverId: 'fs',
      tool: 'list_dir',
    });
    // 完成后 busy 复位。
    expect(result.current.grantBusy).toBe(false);
  });

  it('revokeTool 下推 revoke_trusted_tool，失败返回 false 且暴露错误', async () => {
    mockTauriCommand('list_pending_approvals', (): PendingApproval[] => []);
    mockTauriCommand('revoke_trusted_tool', () => {
      throw new Error('config.io_error: write failed');
    });

    const { result } = renderHook(() => useApprovals());
    await waitFor(() => expect(result.current.state).toBe('ready'));

    let ok = true;
    await act(async () => {
      ok = await result.current.revokeTool('fs', 'list_dir');
    });

    expect(ok).toBe(false);
    expect(getTauriCalls('revoke_trusted_tool')[0]?.args).toEqual({
      serverId: 'fs',
      tool: 'list_dir',
    });
    expect(result.current.actionError).toContain('config.io_error');
    expect(result.current.grantBusy).toBe(false);
  });
});
