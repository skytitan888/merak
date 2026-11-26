// SPDX-License-Identifier: MIT

import { act, renderHook, waitFor } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';

import { getTauriCalls, mockTauriCommand } from '../../test/mockTauri';
import { useSessions } from './useSessions';
import type { SessionSummary } from '../../lib/ipc';

function summary(id: string, title: string, messageCount: number): SessionSummary {
  return {
    id,
    title,
    createdAt: 1_700_000_000_000,
    updatedAt: 1_700_000_000_000,
    messageCount,
    archived: false,
  };
}

describe('useSessions（IPC 替身驱动）', () => {
  it('首载调用 list_sessions 并进入 ready', async () => {
    mockTauriCommand('list_sessions', (): SessionSummary[] => [summary('s1', '会话一', 2)]);

    const { result } = renderHook(() => useSessions());

    await waitFor(() => expect(result.current.state).toBe('ready'));
    expect(result.current.sessions).toHaveLength(1);
    expect(result.current.sessions[0]?.title).toBe('会话一');
    // 首载以 null 表达全量（空串归一 null），归档范围缺省 active。
    const calls = getTauriCalls('list_sessions');
    expect(calls[0]?.args).toEqual({ query: null, scope: 'active' });
  });

  it('create 透传标题、动作后重拉列表，并返回新 id', async () => {
    mockTauriCommand('list_sessions', () => [summary('s2', '新会话', 0)]);
    mockTauriCommand('create_session', () => summary('s2', '新会话', 0));

    const { result } = renderHook(() => useSessions());
    await waitFor(() => expect(result.current.state).toBe('ready'));

    let createdId: string | null = null;
    await act(async () => {
      createdId = await result.current.create('  新会话  ');
    });

    expect(createdId).toBe('s2');
    const createCalls = getTauriCalls('create_session');
    expect(createCalls[createCalls.length - 1]?.args).toEqual({ title: '新会话' });
    // 至少两次 list_sessions：首载 + 动作后 refresh。
    expect(getTauriCalls('list_sessions').length).toBeGreaterThanOrEqual(2);
  });

  it('命令失败时收敛到 error 态而不是抛出', async () => {
    mockTauriCommand('list_sessions', () => {
      throw new Error('boom');
    });

    const { result } = renderHook(() => useSessions());
    await waitFor(() => expect(result.current.state).toBe('error'));
    expect(result.current.error).toContain('boom');
  });

  it('搜索词去抖后以非空 query 下推（空白仍归一 null）', async () => {
    mockTauriCommand('list_sessions', (): SessionSummary[] => []);

    vi.useFakeTimers();
    try {
      const { result } = renderHook(() => useSessions());
      await act(async () => {
        await vi.runAllTimersAsync();
      });

      act(() => {
        result.current.setQuery('关键词');
      });
      await act(async () => {
        await vi.advanceTimersByTimeAsync(250);
      });

      const calls = getTauriCalls('list_sessions');
      const lastArgs = calls[calls.length - 1]?.args;
      expect(lastArgs).toEqual({ query: '关键词', scope: 'active' });
    } finally {
      vi.useRealTimers();
    }
  });

  it('归档/恢复透传命令并按当前范围重拉列表', async () => {
    mockTauriCommand('list_sessions', (args): SessionSummary[] => {
      const scope = (args as { scope?: string } | undefined)?.scope;
      // 归档视图返回一条已归档会话，活跃视图返回空。
      return scope === 'archived' ? [summary('s9', '归档会话', 1)] : [];
    });
    mockTauriCommand('archive_session', (): null => null);
    mockTauriCommand('restore_session', (): null => null);

    const { result } = renderHook(() => useSessions());
    await waitFor(() => expect(result.current.state).toBe('ready'));

    let archived = false;
    await act(async () => {
      archived = await result.current.archive('s1');
    });
    expect(archived).toBe(true);
    expect(getTauriCalls('archive_session').at(-1)?.args).toEqual({ sessionId: 's1' });

    act(() => {
      result.current.setArchiveScope('archived');
    });
    await waitFor(() => expect(result.current.archiveScope).toBe('archived'));
    expect(getTauriCalls('list_sessions').at(-1)?.args).toEqual({
      query: null,
      scope: 'archived',
    });
    expect(result.current.sessions[0]?.id).toBe('s9');

    let restored = false;
    await act(async () => {
      restored = await result.current.restore('s9');
    });
    expect(restored).toBe(true);
    expect(getTauriCalls('restore_session').at(-1)?.args).toEqual({ sessionId: 's9' });
  });
});
