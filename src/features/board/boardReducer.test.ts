// SPDX-License-Identifier: MIT

import { describe, expect, it } from 'vitest';

import type { BoardSnapshot } from '../../lib/ipc';
import {
  INITIAL_BOARD_STATE,
  applyBoardSnapshot,
  hasRuns,
  reconcileBoardSnapshot,
} from './boardReducer';

/** 构造最小合法快照；只覆盖断言用到的字段，计数结构保持完整。 */
function snapshot(seq: number, total: number): BoardSnapshot {
  return {
    boardId: 'board-1',
    seq,
    runs: [],
    total,
    allTerminal: false,
    counts: {
      queued: 0,
      running: 0,
      waitingApproval: 0,
      succeeded: 0,
      failed: 0,
      cancelled: 0,
    },
  };
}

describe('boardReducer（seq 守门纯函数）', () => {
  it('初始态无快照且无缺口', () => {
    expect(INITIAL_BOARD_STATE.snapshot).toBeNull();
    expect(INITIAL_BOARD_STATE.lastSeq).toBe(-1);
    expect(INITIAL_BOARD_STATE.gapDetected).toBe(false);
    expect(hasRuns(INITIAL_BOARD_STATE)).toBe(false);
  });

  it('首个快照从 seq 0 起：采纳且不标缺口', () => {
    const next = applyBoardSnapshot(INITIAL_BOARD_STATE, snapshot(0, 1));
    expect(next.snapshot?.seq).toBe(0);
    expect(next.lastSeq).toBe(0);
    expect(next.gapDetected).toBe(false);
    expect(hasRuns(next)).toBe(true);
  });

  it('冷启动错过事件（首快照 seq>0）：采纳但标记缺口触发对账', () => {
    const next = applyBoardSnapshot(INITIAL_BOARD_STATE, snapshot(5, 2));
    expect(next.snapshot?.seq).toBe(5);
    expect(next.gapDetected).toBe(true);
  });

  it('连续 seq 正常采纳且无缺口', () => {
    const first = applyBoardSnapshot(INITIAL_BOARD_STATE, snapshot(0, 1));
    const second = applyBoardSnapshot(first, snapshot(1, 1));
    expect(second.lastSeq).toBe(1);
    expect(second.gapDetected).toBe(false);
    expect(second.droppedStale).toBe(0);
  });

  it('seq 跳号：采纳最新投影但标记缺口', () => {
    const first = applyBoardSnapshot(INITIAL_BOARD_STATE, snapshot(0, 1));
    const gapped = applyBoardSnapshot(first, snapshot(3, 1));
    expect(gapped.lastSeq).toBe(3);
    expect(gapped.gapDetected).toBe(true);
  });

  it('乱序/重复（更小或相等 seq）被丢弃，仅累加 droppedStale，投影不变', () => {
    const first = applyBoardSnapshot(INITIAL_BOARD_STATE, snapshot(2, 1));
    const stale = applyBoardSnapshot(first, snapshot(1, 99));
    expect(stale.snapshot?.total).toBe(1);
    expect(stale.lastSeq).toBe(2);
    expect(stale.droppedStale).toBe(1);

    const duplicate = applyBoardSnapshot(first, snapshot(2, 99));
    expect(duplicate.snapshot?.total).toBe(1);
    expect(duplicate.droppedStale).toBe(1);
  });

  it('reconcile 无条件采纳权威快照并清缺口', () => {
    const gapped = applyBoardSnapshot(INITIAL_BOARD_STATE, snapshot(7, 3));
    expect(gapped.gapDetected).toBe(true);
    const reconciled = reconcileBoardSnapshot(gapped, snapshot(4, 3));
    expect(reconciled.snapshot?.seq).toBe(4);
    expect(reconciled.lastSeq).toBe(4);
    expect(reconciled.gapDetected).toBe(false);
  });

  it('reconcile 收到更旧权威快照：仍采纳但记一次 droppedStale', () => {
    const current = applyBoardSnapshot(
      applyBoardSnapshot(INITIAL_BOARD_STATE, snapshot(0, 1)),
      snapshot(5, 1)
    );
    const reconciled = reconcileBoardSnapshot(current, snapshot(3, 1));
    expect(reconciled.lastSeq).toBe(3);
    expect(reconciled.gapDetected).toBe(false);
    expect(reconciled.droppedStale).toBe(current.droppedStale + 1);
  });
});
