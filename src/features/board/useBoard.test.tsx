// SPDX-License-Identifier: MIT

import { act, renderHook, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import type { BoardSnapshot } from '../../lib/ipc';
import {
  emitTauriEvent,
  getTauriCalls,
  mockTauriCommand,
  resetMockTauriRuntime,
} from '../../test/mockTauri';
import { useBoard } from './useBoard';

/** 物理事件频道（bindings makeEvent 的名字），useBoard 经 useEvent('boardStatusEvent') 订阅。 */
const BOARD_EVENT = 'board-status-event';

function makeSnapshot(
  seq: number,
  total: number,
  status: BoardSnapshot['runs'][number]['status'] = 'running'
): BoardSnapshot {
  return {
    boardId: 'board-hook',
    seq,
    runs:
      total > 0
        ? [
            {
              runId: 'run-1',
              agentId: 'agent-1',
              status,
              waitingApproval: false,
              createdAt: 1000,
              updatedAt: 2000,
            },
          ]
        : [],
    total,
    allTerminal: false,
    counts: {
      queued: status === 'queued' ? total : 0,
      running: status === 'running' ? total : 0,
      waitingApproval: 0,
      succeeded: status === 'succeeded' ? total : 0,
      failed: status === 'failed' ? total : 0,
      cancelled: status === 'cancelled' ? total : 0,
    },
  };
}

function emit(snapshot: BoardSnapshot): void {
  act(() => {
    emitTauriEvent(BOARD_EVENT, { snapshot });
  });
}

describe('useBoard（事件驱动 + seq 缺口对账）', () => {
  beforeEach(() => {
    resetMockTauriRuntime();
  });

  it('未收到事件前无快照，且不主动发 get_board_snapshot', () => {
    const { result } = renderHook(() => useBoard());
    expect(result.current.state.snapshot).toBeNull();
    expect(getTauriCalls('get_board_snapshot')).toHaveLength(0);
    expect(result.current.reconcileStatus).toBe('idle');
  });

  it('收到连续 seq 快照后整包采纳，无对账请求', () => {
    const { result } = renderHook(() => useBoard());
    emit(makeSnapshot(0, 1));
    emit(makeSnapshot(1, 1));
    expect(result.current.state.lastSeq).toBe(1);
    expect(result.current.state.gapDetected).toBe(false);
    expect(result.current.state.snapshot?.total).toBe(1);
    expect(getTauriCalls('get_board_snapshot')).toHaveLength(0);
  });

  it('检测到 seq 缺口自动拉权威快照对账，成功后清缺口', async () => {
    const authoritative = makeSnapshot(3, 2);
    mockTauriCommand('get_board_snapshot', () => authoritative);

    const { result } = renderHook(() => useBoard());
    // 先收到 seq 0，再跳到 seq 2（缺口），触发自动 reconcile。
    emit(makeSnapshot(0, 1));
    emit(makeSnapshot(2, 1));
    expect(result.current.state.gapDetected).toBe(true);

    await waitFor(() => expect(result.current.reconcileStatus).toBe('reconciled'));
    expect(getTauriCalls('get_board_snapshot')[0]?.args).toEqual({ boardId: 'board-hook' });
    expect(result.current.state.gapDetected).toBe(false);
    expect(result.current.state.snapshot?.total).toBe(2);
  });

  it('对账失败保留缺口并标记 failed，手动 reconcile 可重试成功', async () => {
    const failMock = vi.fn(() => Promise.reject(new Error('offline')));
    mockTauriCommand('get_board_snapshot', failMock);

    const { result } = renderHook(() => useBoard());
    emit(makeSnapshot(0, 1));
    emit(makeSnapshot(4, 1));

    await waitFor(() => expect(result.current.reconcileStatus).toBe('failed'));
    expect(result.current.state.gapDetected).toBe(true);
    const failedCalls = failMock.mock.calls.length;
    expect(failedCalls).toBeGreaterThan(0);

    // 换成成功 handler 后手动重试。
    mockTauriCommand('get_board_snapshot', () => makeSnapshot(4, 1));
    await act(async () => {
      await result.current.reconcile();
    });
    expect(result.current.reconcileStatus).toBe('reconciled');
    expect(result.current.state.gapDetected).toBe(false);
  });

  it('乱序旧快照被丢弃，投影保持最新', async () => {
    const { result } = renderHook(() => useBoard());
    emit(makeSnapshot(2, 3));
    emit(makeSnapshot(1, 99));
    // 丢弃乱序仍会累加 droppedStale 触发一次 state 更新，用 waitFor 在 act 内等刷新落定。
    await waitFor(() => expect(result.current.state.droppedStale).toBe(1));
    expect(result.current.state.lastSeq).toBe(2);
    expect(result.current.state.snapshot?.total).toBe(3);
  });
});
