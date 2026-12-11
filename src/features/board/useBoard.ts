// SPDX-License-Identifier: MIT

/**
 * 看板数据编排 hook（M2S10）。
 *
 * 职责：
 * - 订阅 `board:status` 事件，经 `applyBoardSnapshot` 做 seq 守门与整包替换；
 * - 检测到 seq 缺口/乱序标记时，用 `get_board_snapshot` 拉权威快照对账（reconcile）；
 * - 不臆造 boardId：board 标识取自收到的快照本身，未收到任何事件前不发快照命令
 *   （后端尚无 run 时本就没有板，避免发明必须与 Rust 对齐的 wire 常量）。
 *
 * 单一 useReducer 承载全部状态：事件 action 与对账 action 都落到同一份 BoardState，
 * 杜绝双 reducer 各自维护导致的快照割裂。
 *
 * react-hooks 纪律：effect 内不做同步 setState（事件 dispatch 在回调、对账 dispatch 在
 * await 之后）；ref 仅在 effect/事件回调读写，渲染期不碰；非 Tauri 环境安全降级。
 */
import { useCallback, useEffect, useReducer, useRef } from 'react';

import { useEvent } from '../../lib/events/useEvent';
import { ipc, isTauriRuntime, type BoardSnapshot } from '../../lib/ipc';
import {
  INITIAL_BOARD_STATE,
  applyBoardSnapshot,
  reconcileBoardSnapshot,
  type BoardState,
} from './boardReducer';

/** 对账的可观测结果，供 UI 决定是否展示「重连对账」提示/重试。 */
export type ReconcileStatus = 'idle' | 'reconciling' | 'reconciled' | 'failed';

type BoardAction =
  { kind: 'event'; snapshot: BoardSnapshot } | { kind: 'reconcile'; snapshot: BoardSnapshot };

function boardReducer(prev: BoardState, action: BoardAction): BoardState {
  if (action.kind === 'event') {
    return applyBoardSnapshot(prev, action.snapshot);
  }
  return reconcileBoardSnapshot(prev, action.snapshot);
}

export interface UseBoardResult {
  state: BoardState;
  reconcileStatus: ReconcileStatus;
  /** 手动触发一次权威快照对账（重连/用户重试）；无已知板时为 no-op。 */
  reconcile: () => Promise<void>;
}

export function useBoard(): UseBoardResult {
  const [state, dispatch] = useReducer(boardReducer, INITIAL_BOARD_STATE);
  const [reconcileStatus, dispatchReconcileStatus] = useReducer(
    (_prev: ReconcileStatus, next: ReconcileStatus): ReconcileStatus => next,
    'idle'
  );

  // 最新 boardId 与在途对账标记存 ref：让事件回调/对账函数读到最新值而不进订阅依赖。
  const boardIdRef = useRef<string | null>(null);
  const reconcilingRef = useRef(false);

  // 事件订阅：先记录 boardId，再交 reducer 做 seq 守门（回调路径，非渲染期写 ref）。
  useEvent('boardStatusEvent', (payload) => {
    boardIdRef.current = payload.snapshot.boardId;
    dispatch({ kind: 'event', snapshot: payload.snapshot });
  });

  const reconcile = useCallback(async (): Promise<void> => {
    if (!isTauriRuntime()) return;
    const boardId = boardIdRef.current;
    if (!boardId || reconcilingRef.current) return;
    reconcilingRef.current = true;
    dispatchReconcileStatus('reconciling');
    try {
      const authoritative = await ipc.getBoardSnapshot(boardId);
      dispatch({ kind: 'reconcile', snapshot: authoritative });
      dispatchReconcileStatus('reconciled');
    } catch {
      // 对账失败不破坏已有投影：reducer 未被调用，gapDetected 保留，UI 可重试。
      dispatchReconcileStatus('failed');
    } finally {
      reconcilingRef.current = false;
    }
  }, []);

  // 缺口自动对账：gapDetected 置位后走 await 路径（非 effect 同步 setState）。
  useEffect(() => {
    if (!state.gapDetected) return;
    let cancelled = false;
    void (async () => {
      await reconcile();
      if (cancelled) return;
    })();
    return () => {
      cancelled = true;
    };
  }, [state.gapDetected, reconcile]);

  return { state, reconcileStatus, reconcile };
}
