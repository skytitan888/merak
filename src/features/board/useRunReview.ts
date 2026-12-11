// SPDX-License-Identifier: MIT

/**
 * 单个并行 run 的检查点/diff/回滚数据 hook（M2S11，多 agent 安全边界前端）。
 *
 * 与 useCheckpoints（会话级，键 sessionId）平行：本 hook 的隔离键是 **runId**，
 * 每个看板 AgentCard 各自实例化一个，天然按 run 分组、互不可见对方检查点。所有 IPC
 * 命令都带同一 runId，后端再以 `id AND run_id` 双条件兜底，前端不持有跨 run 数据。
 *
 * 设计约束（对齐 useCheckpoints）：
 * - 读写经强类型 `ipc` 命令；非 Tauri 环境转可展示错误，不抛裸异常。
 * - effect 体不做同步 setState（微任务绕行，满足 react-hooks set-state-in-effect）。
 * - 写动作独立 busy/error + actionSeq 竞态保护，成功后重拉列表，回滚后刷新 diff。
 * - 「接受」是纯前端审查态（按文件），不落库不打 IPC，切换检查点/卸载即重置。
 */
import { useCallback, useEffect, useRef, useState } from 'react';

import { useI18n } from '../../lib/i18n';
import { ipc, isTauriRuntime } from '../../lib/ipc';
import type { RunCheckpointSummary, RunRollbackResult } from '../../lib/ipc';

export type RunReviewLoadState = 'loading' | 'ready' | 'error';

const OUTSIDE_TAURI_HINT =
  'Native bridge unavailable. Run `pnpm tauri:dev`; plain browser preview has no IPC.';

function describeError(e: unknown): string {
  const appError = e as { code?: string; message?: string };
  return appError.message ?? appError.code ?? String(e);
}

export interface UseRunReviewResult {
  checkpoints: RunCheckpointSummary[];
  state: RunReviewLoadState;
  error: string | null;
  selectedCheckpointId: string;
  selectCheckpoint: (id: string) => void;
  diffText: string;
  diffLoading: boolean;
  diffError: string | null;
  busy: boolean;
  actionError: string | null;
  clearActionError: () => void;
  lastRollback: RunRollbackResult | null;
  createCheckpoint: (label: string) => Promise<boolean>;
  rollback: (checkpointId: string) => Promise<boolean>;
}

export function useRunReview(runId: string): UseRunReviewResult {
  const { t } = useI18n();
  const [checkpoints, setCheckpoints] = useState<RunCheckpointSummary[]>([]);
  const [state, setState] = useState<RunReviewLoadState>('loading');
  const [error, setError] = useState<string | null>(null);

  const [selectedCheckpointId, setSelectedCheckpointId] = useState('');
  const [diffText, setDiffText] = useState('');
  const [diffLoading, setDiffLoading] = useState(false);
  const [diffError, setDiffError] = useState<string | null>(null);

  const [busy, setBusy] = useState(false);
  const [actionError, setActionError] = useState<string | null>(null);
  const [lastRollback, setLastRollback] = useState<RunRollbackResult | null>(null);

  const actionSeq = useRef(0);

  const loadList = useCallback(async (id: string): Promise<void> => {
    if (id === '') {
      setCheckpoints([]);
      setState('ready');
      setError(null);
      return;
    }
    setState('loading');
    try {
      const rows = await ipc.listRunCheckpoints(id);
      setCheckpoints(rows);
      setState('ready');
      setError(null);
    } catch (e) {
      setCheckpoints([]);
      setState('error');
      setError(describeError(e));
    }
  }, []);

  useEffect(() => {
    let cancelled = false;
    async function run(): Promise<void> {
      // 微任务绕行：首帧 setState 移出 effect 同步体。
      await Promise.resolve();
      if (cancelled) return;
      // 切换 run 先清空 diff 选择与回滚反馈，杜绝上一 run 状态串显。
      setSelectedCheckpointId('');
      setDiffText('');
      setDiffError(null);
      setLastRollback(null);
      await loadList(runId);
    }
    void run();
    return () => {
      cancelled = true;
    };
  }, [runId, loadList]);

  const selectCheckpoint = useCallback((id: string): void => {
    setSelectedCheckpointId(id);
  }, []);

  const loadDiff = useCallback(async (id: string, checkpointId: string): Promise<void> => {
    if (checkpointId === '') {
      setDiffText('');
      setDiffError(null);
      setDiffLoading(false);
      return;
    }
    setDiffLoading(true);
    setDiffError(null);
    try {
      const text = await ipc.diffRunCheckpoint(id, checkpointId);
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
      await loadDiff(runId, selectedCheckpointId);
    }
    void run();
    return () => {
      cancelled = true;
    };
  }, [runId, selectedCheckpointId, loadDiff]);

  const createCheckpoint = useCallback(
    async (label: string): Promise<boolean> => {
      if (!isTauriRuntime()) {
        setActionError(OUTSIDE_TAURI_HINT);
        return false;
      }
      const trimmed = label.trim();
      if (trimmed === '') {
        setActionError(t('board.review.error.labelRequired'));
        return false;
      }
      const seq = ++actionSeq.current;
      setBusy(true);
      setActionError(null);
      try {
        await ipc.createRunCheckpoint(runId, trimmed);
        const rows = await ipc.listRunCheckpoints(runId);
        if (actionSeq.current === seq) setCheckpoints(rows);
        return true;
      } catch (e) {
        if (actionSeq.current === seq) setActionError(describeError(e));
        return false;
      } finally {
        if (actionSeq.current === seq) setBusy(false);
      }
    },
    [runId, t]
  );

  const rollback = useCallback(
    async (checkpointId: string): Promise<boolean> => {
      if (!isTauriRuntime()) {
        setActionError(OUTSIDE_TAURI_HINT);
        return false;
      }
      const seq = ++actionSeq.current;
      setBusy(true);
      setActionError(null);
      try {
        const result = await ipc.rollbackRunCheckpoint(runId, checkpointId);
        if (actionSeq.current === seq) {
          setLastRollback(result);
          await loadDiff(runId, selectedCheckpointId);
        }
        await loadList(runId);
        return true;
      } catch (e) {
        if (actionSeq.current === seq) setActionError(describeError(e));
        return false;
      } finally {
        if (actionSeq.current === seq) setBusy(false);
      }
    },
    [runId, selectedCheckpointId, loadDiff, loadList]
  );

  const clearActionError = useCallback(() => setActionError(null), []);

  return {
    checkpoints,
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
    rollback,
  };
}
