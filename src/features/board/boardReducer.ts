// SPDX-License-Identifier: MIT

/**
 * 看板状态机纯函数核心（M2S10）。
 *
 * 与后端事件溯源（Rust `orchestr::board`，ADR-0071）对齐：后端每成功投影一次
 * 发一条携带完整 `BoardSnapshot` 的 `board:status` 事件，`seq` 单调递增。前端不做
 * 增量 patch，只做「整包快照替换 + seq 守门」，把乱序/缺口检测收敛到这里，无 React、
 * 无 IPC、无 DOM，全部可离线单测。
 *
 * 设计取舍：
 * - 只接受 `seq > lastSeq` 的快照，乱序（更小/相等 seq）直接丢弃，避免旧投影覆盖新态；
 * - 检测到 seq 跳号（nextSeq !== lastSeq + 1）不本地猜测，标记 `gapDetected`，由 hook
 *   触发 `get_board_snapshot` 权威对账；
 * - 首个快照（lastSeq<0）从 0 起跳号不算缺口（冷启动可能错过若干条），同样置位让 hook 对账。
 */
import type { BoardSnapshot } from '../../lib/ipc';

/** 看板前端状态：当前快照（未收到任何事件前为 null）+ 元信息。 */
export interface BoardState {
  /** 已采纳的最新权威快照；null 表示尚未收到任何 board:status 事件。 */
  snapshot: BoardSnapshot | null;
  /** 已采纳快照的最大 seq；-1 为初始哨兵。 */
  lastSeq: number;
  /** 检测到 seq 跳号/冷启动缺口，需要一次快照命令对账。对账成功后由 reducer 清零。 */
  gapDetected: boolean;
  /** 被丢弃的乱序/重复事件计数（可观测，不参与渲染正确性）。 */
  droppedStale: number;
}

export const INITIAL_BOARD_STATE: BoardState = {
  snapshot: null,
  lastSeq: -1,
  gapDetected: false,
  droppedStale: 0,
};

/**
 * 处理一条 board:status 快照事件。
 *
 * @param state    当前前端状态。
 * @param snapshot 事件携带的完整快照（已由 IPC 层反序列化为强类型 DTO）。
 * @returns 新状态；乱序/重复时返回等价状态（仅累加 droppedStale）。
 */
export function applyBoardSnapshot(state: BoardState, snapshot: BoardSnapshot): BoardState {
  const nextSeq = snapshot.seq;

  // 守门：只接受更新的 seq。相等或更旧的快照一律丢弃，计数后保持现有投影。
  if (state.lastSeq >= 0 && nextSeq <= state.lastSeq) {
    return { ...state, droppedStale: state.droppedStale + 1 };
  }

  // 首个快照：冷启动可能错过事件，标记一次对账缺口；后续严格要求连续。
  const isFirst = state.lastSeq < 0;
  const hasGap = isFirst ? nextSeq > 0 : nextSeq !== state.lastSeq + 1;

  return {
    snapshot,
    lastSeq: nextSeq,
    gapDetected: hasGap,
    droppedStale: state.droppedStale,
  };
}

/**
 * 用 `get_board_snapshot` 拉回的权威快照对账（重连/缺口兜底）。
 *
 * 对账快照是后端当前真相：无论 seq 新旧都采纳，并清掉缺口标记。若权威 seq 比本地
 * 还旧（异常但不致命），仍以权威为准但保留一次 droppedStale 记账以便观测。
 */
export function reconcileBoardSnapshot(
  state: BoardState,
  authoritative: BoardSnapshot
): BoardState {
  const older = state.lastSeq >= 0 && authoritative.seq < state.lastSeq;
  return {
    snapshot: authoritative,
    lastSeq: authoritative.seq,
    gapDetected: false,
    droppedStale: state.droppedStale + (older ? 1 : 0),
  };
}

/** 看板是否已有任何 run（区分「未开始/空板」与「有数据」）。 */
export function hasRuns(state: BoardState): boolean {
  return (state.snapshot?.total ?? 0) > 0;
}
