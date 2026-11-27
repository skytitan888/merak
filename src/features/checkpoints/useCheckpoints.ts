// SPDX-License-Identifier: MIT

/**
 * 检查点与目录快照的数据 hook（M1S12，F4 前端）。
 *
 * 聚合两条后端链路，统一供 diff 同屏视图消费：
 * - worktree 检查点（M1S17）：create/list/diff/rollback，diff 返回 unified diff 文本；
 * - 通用目录快照（M1S18）：create/list/rollback（无 diff 命令，回滚结果自带字节对拍）。
 *
 * 设计约束（对齐 useAuditChain/useSessions）：
 * - 所有读写经 `ipc` 强类型命令；非 Tauri 环境由 Proxy 抛可诊断错误，转可展示状态。
 * - 首载/会话切换走异步 effect + cancelled，effect 体不做同步 setState（微任务绕行）。
 * - 写动作（建检查点/回滚）走独立 busy/error，成功后重拉对应列表；回滚额外刷新 diff。
 * - 「接受」是纯前端审查态（逐项/整批），不落库不打 IPC，组件卸载或切换检查点即重置。
 */
import { useCallback, useEffect, useRef, useState } from 'react';

import { useI18n } from '../../lib/i18n';
import { ipc, isTauriRuntime } from '../../lib/ipc';
import type {
  CheckpointSummary,
  DirectoryRollbackResult,
  DirectorySnapshotSummary,
  RollbackResult,
} from '../../lib/ipc';

export type CheckpointLoadState = 'loading' | 'ready' | 'error';

const OUTSIDE_TAURI_HINT =
  'Native bridge unavailable. Run `pnpm tauri:dev`; plain browser preview has no IPC.';

function describeError(e: unknown): string {
  const appError = e as { code?: string; message?: string };
  return appError.message ?? appError.code ?? String(e);
}

export interface UseCheckpointsResult {
  checkpoints: CheckpointSummary[];
  snapshots: DirectorySnapshotSummary[];
  state: CheckpointLoadState;
  error: string | null;
  /** 当前选中查看 diff 的 worktree 检查点 id（空串=未选）。 */
  selectedCheckpointId: string;
  selectCheckpoint: (id: string) => void;
  /** 选中检查点的 unified diff 原文；空串表示无差异或尚未加载。 */
  diffText: string;
  diffLoading: boolean;
  diffError: string | null;
  busy: boolean;
  actionError: string | null;
  clearActionError: () => void;
  /** 最近一次回滚结果（worktree 或目录快照），供字节对拍可视化；null=尚未回滚。 */
  lastRollback:
    | { kind: 'checkpoint'; result: RollbackResult }
    | { kind: 'snapshot'; result: DirectoryRollbackResult }
    | null;
  createCheckpoint: (label: string) => Promise<boolean>;
  createSnapshot: (sourceDir: string, label: string) => Promise<boolean>;
  rollbackCheckpoint: (checkpointId: string) => Promise<boolean>;
  rollbackSnapshot: (snapshotId: string) => Promise<boolean>;
}

export function useCheckpoints(sessionId: string): UseCheckpointsResult {
  const { t } = useI18n();
  const [checkpoints, setCheckpoints] = useState<CheckpointSummary[]>([]);
  const [snapshots, setSnapshots] = useState<DirectorySnapshotSummary[]>([]);
  const [state, setState] = useState<CheckpointLoadState>('loading');
  const [error, setError] = useState<string | null>(null);

  const [selectedCheckpointId, setSelectedCheckpointId] = useState('');
  const [diffText, setDiffText] = useState('');
  const [diffLoading, setDiffLoading] = useState(false);
  const [diffError, setDiffError] = useState<string | null>(null);

  const [busy, setBusy] = useState(false);
  const [actionError, setActionError] = useState<string | null>(null);
  const [lastRollback, setLastRollback] = useState<UseCheckpointsResult['lastRollback']>(null);

  const actionSeq = useRef(0);

  // 首载/会话切换：并发拉检查点与目录快照两个列表。
  const loadLists = useCallback(async (sid: string): Promise<void> => {
    if (sid === '') {
      setCheckpoints([]);
      setSnapshots([]);
      setState('ready');
      setError(null);
      return;
    }
    setState('loading');
    try {
      const [cpRows, snapRows] = await Promise.all([
        ipc.listCheckpoints(sid),
        ipc.listDirectorySnapshots(sid),
      ]);
      setCheckpoints(cpRows);
      setSnapshots(snapRows);
      setState('ready');
      setError(null);
    } catch (e) {
      setCheckpoints([]);
      setSnapshots([]);
      setState('error');
      setError(describeError(e));
    }
  }, []);

  useEffect(() => {
    let cancelled = false;
    async function run(): Promise<void> {
      // 微任务绕行：把首帧 setState 移出 effect 同步体（react-hooks set-state-in-effect）。
      await Promise.resolve();
      if (cancelled) return;
      // 切换会话先清空 diff 选择与回滚反馈，避免上一会话状态串显。
      setSelectedCheckpointId('');
      setDiffText('');
      setDiffError(null);
      setLastRollback(null);
      await loadLists(sessionId);
    }
    void run();
    return () => {
      cancelled = true;
    };
  }, [sessionId, loadLists]);

  const selectCheckpoint = useCallback((id: string): void => {
    setSelectedCheckpointId(id);
  }, []);

  // 选中检查点变化时拉 diff；空选清空。
  const loadDiff = useCallback(async (sid: string, checkpointId: string): Promise<void> => {
    if (checkpointId === '') {
      setDiffText('');
      setDiffError(null);
      setDiffLoading(false);
      return;
    }
    setDiffLoading(true);
    setDiffError(null);
    try {
      const text = await ipc.diffCheckpoint(sid, checkpointId);
      setDiffText(text);
    } catch (e) {
      setDiffText('');
      setDiffError(describeError(e));
    } finally {
      setDiffLoading(false);
    }
  }, []);

  useEffect(() => {
    let cancelled = false;
    async function run(): Promise<void> {
      await Promise.resolve();
      if (cancelled) return;
      await loadDiff(sessionId, selectedCheckpointId);
    }
    void run();
    return () => {
      cancelled = true;
    };
  }, [sessionId, selectedCheckpointId, loadDiff]);

  const createCheckpoint = useCallback(
    async (label: string): Promise<boolean> => {
      if (!isTauriRuntime()) {
        setActionError(OUTSIDE_TAURI_HINT);
        return false;
      }
      const trimmed = label.trim();
      if (trimmed === '') {
        setActionError(t('checkpoints.error.labelRequired'));
        return false;
      }
      const seq = ++actionSeq.current;
      setBusy(true);
      setActionError(null);
      try {
        await ipc.createCheckpoint(sessionId, trimmed);
        const rows = await ipc.listCheckpoints(sessionId);
        if (actionSeq.current === seq) setCheckpoints(rows);
        return true;
      } catch (e) {
        if (actionSeq.current === seq) setActionError(describeError(e));
        return false;
      } finally {
        if (actionSeq.current === seq) setBusy(false);
      }
    },
    [sessionId, t]
  );

  const createSnapshot = useCallback(
    async (sourceDir: string, label: string): Promise<boolean> => {
      if (!isTauriRuntime()) {
        setActionError(OUTSIDE_TAURI_HINT);
        return false;
      }
      const dir = sourceDir.trim();
      const trimmed = label.trim();
      if (dir === '') {
        setActionError(t('checkpoints.error.sourceDirRequired'));
        return false;
      }
      if (trimmed === '') {
        setActionError(t('checkpoints.error.snapshotLabelRequired'));
        return false;
      }
      const seq = ++actionSeq.current;
      setBusy(true);
      setActionError(null);
      try {
        await ipc.createDirectorySnapshot(sessionId, dir, trimmed);
        const rows = await ipc.listDirectorySnapshots(sessionId);
        if (actionSeq.current === seq) setSnapshots(rows);
        return true;
      } catch (e) {
        if (actionSeq.current === seq) setActionError(describeError(e));
        return false;
      } finally {
        if (actionSeq.current === seq) setBusy(false);
      }
    },
    [sessionId, t]
  );

  const rollbackCheckpoint = useCallback(
    async (checkpointId: string): Promise<boolean> => {
      if (!isTauriRuntime()) {
        setActionError(OUTSIDE_TAURI_HINT);
        return false;
      }
      const seq = ++actionSeq.current;
      setBusy(true);
      setActionError(null);
      try {
        const result = await ipc.rollbackCheckpoint(sessionId, checkpointId);
        if (actionSeq.current === seq) {
          setLastRollback({ kind: 'checkpoint', result });
          // 回滚改变工作树，刷新当前 diff 与列表。
          await loadDiff(sessionId, selectedCheckpointId);
        }
        await loadLists(sessionId);
        return true;
      } catch (e) {
        if (actionSeq.current === seq) setActionError(describeError(e));
        return false;
      } finally {
        if (actionSeq.current === seq) setBusy(false);
      }
    },
    [sessionId, selectedCheckpointId, loadDiff, loadLists]
  );

  const rollbackSnapshot = useCallback(
    async (snapshotId: string): Promise<boolean> => {
      if (!isTauriRuntime()) {
        setActionError(OUTSIDE_TAURI_HINT);
        return false;
      }
      const seq = ++actionSeq.current;
      setBusy(true);
      setActionError(null);
      try {
        const result = await ipc.rollbackDirectorySnapshot(sessionId, snapshotId);
        if (actionSeq.current === seq) {
          setLastRollback({ kind: 'snapshot', result });
        }
        await loadLists(sessionId);
        return true;
      } catch (e) {
        if (actionSeq.current === seq) setActionError(describeError(e));
        return false;
      } finally {
        if (actionSeq.current === seq) setBusy(false);
      }
    },
    [sessionId, loadLists]
  );

  const clearActionError = useCallback(() => setActionError(null), []);

  return {
    checkpoints,
    snapshots,
    state,
    error,
    selectedCheckpointId,
    selectCheckpoint,
    diffText,
    diffLoading,
    diffError,
    busy,
    actionError,
    clearActionError,
    lastRollback,
    createCheckpoint,
    createSnapshot,
    rollbackCheckpoint,
    rollbackSnapshot,
  };
}
