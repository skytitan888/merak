// SPDX-License-Identifier: MIT

/**
 * 任务级审计链数据 hook（M1S19，F10 补全）。
 *
 * 单一数据源：会话摘要来自 `ipc.listSessions`，选中会话的完整动作链来自
 * `ipc.queryTaskAuditChain`（后端固定按 ts ASC, id ASC 因果正序返回）。
 * 导出复用 `ipc.exportTaskAuditJsonl`，路径由调用方输入（离线零依赖，不引入 dialog 插件）。
 * 设计约束（对齐 useSessions/useMcpServers）：
 * - 所有读写经 `ipc` 强类型命令；非 Tauri 环境由 ipc Proxy 抛可诊断错误，转可展示状态。
 * - 首载/切换会话均走异步 effect + cancelled 标志，禁止在 effect 体同步 setState。
 * - 动作经统一 busy/actionError 收敛；导出成功与否都不重拉链（只读命令不改库）。
 */
import { useCallback, useEffect, useRef, useState } from 'react';

import { useI18n } from '../../lib/i18n';
import { ipc, isTauriRuntime } from '../../lib/ipc';
import type { AuditEvent, AuditExportResult, SessionSummary } from '../../lib/ipc';

export type AuditChainLoadState = 'loading' | 'ready' | 'error';

/** 单次动作链查询的上限（与后端 1000 上限对齐，前端默认取一个足够覆盖单任务的值）。 */
const DEFAULT_CHAIN_LIMIT = 500;

const OUTSIDE_TAURI_HINT =
  'Native bridge unavailable. Run `pnpm tauri:dev`; plain browser preview has no IPC.';

function describeError(e: unknown): string {
  const appError = e as { code?: string; message?: string };
  return appError.message ?? appError.code ?? String(e);
}

export interface UseAuditChainResult {
  sessions: SessionSummary[];
  /** 当前选中的会话 id（空串表示尚未选择）。 */
  selectedSessionId: string;
  selectSession: (sessionId: string) => void;
  chain: AuditEvent[];
  state: AuditChainLoadState;
  error: string | null;
  exportBusy: boolean;
  exportError: string | null;
  clearExportError: () => void;
  /** 最近一次导出结果（路径+行数），供视图展示成功反馈。 */
  lastExport: AuditExportResult | null;
  /** 导出当前会话动作链到 path（JSONL）；成功返回结果，失败返回 null。 */
  exportChain: (path: string) => Promise<AuditExportResult | null>;
}

export function useAuditChain(): UseAuditChainResult {
  const { t } = useI18n();
  const [sessions, setSessions] = useState<SessionSummary[]>([]);
  const [selectedSessionId, setSelectedSessionId] = useState('');
  const [chain, setChain] = useState<AuditEvent[]>([]);
  const [state, setState] = useState<AuditChainLoadState>('loading');
  const [error, setError] = useState<string | null>(null);
  const [exportBusy, setExportBusy] = useState(false);
  const [exportError, setExportError] = useState<string | null>(null);
  const [lastExport, setLastExport] = useState<AuditExportResult | null>(null);

  // 首载拉会话列表（异步 effect，setState 均在 await 之后）。
  useEffect(() => {
    let cancelled = false;
    async function initial(): Promise<void> {
      try {
        const rows = await ipc.listSessions(null, 'all');
        if (!cancelled) {
          setSessions(rows);
          // 默认选最近一个会话（listSessions 已按最近活动倒序），无会话则留空。
          const first = rows[0];
          if (first) {
            setSelectedSessionId(first.id);
          }
        }
      } catch (e) {
        if (!cancelled) {
          setError(describeError(e));
        }
      }
    }
    void initial();
    return () => {
      cancelled = true;
    };
  }, []);

  // 选中会话变化时拉动作链；sessionId 为空（无会话）时清空并视为就绪。
  const loadChain = useCallback(async (sessionId: string): Promise<void> => {
    if (sessionId === '') {
      setChain([]);
      setState('ready');
      setError(null);
      return;
    }
    setState('loading');
    try {
      const rows = await ipc.queryTaskAuditChain(sessionId, null, DEFAULT_CHAIN_LIMIT);
      setChain(rows);
      setState('ready');
      setError(null);
    } catch (e) {
      setChain([]);
      setState('error');
      setError(describeError(e));
    }
  }, []);

  useEffect(() => {
    let cancelled = false;
    async function run(): Promise<void> {
      // 微任务绕行：把 setState 移出 effect 同步体（react-hooks set-state-in-effect 规则）。
      await Promise.resolve();
      if (cancelled) return;
      await loadChain(selectedSessionId);
    }
    void run();
    return () => {
      cancelled = true;
    };
  }, [selectedSessionId, loadChain]);

  const selectSession = useCallback((sessionId: string): void => {
    setSelectedSessionId(sessionId);
  }, []);

  const actionSeq = useRef(0);
  const exportChain = useCallback(
    async (path: string): Promise<AuditExportResult | null> => {
      if (!isTauriRuntime()) {
        setExportError(OUTSIDE_TAURI_HINT);
        return null;
      }
      const trimmed = path.trim();
      if (trimmed === '') {
        setExportError(t('security.error.pathRequired'));
        return null;
      }
      if (selectedSessionId === '') {
        setExportError(t('security.error.sessionRequired'));
        return null;
      }
      const seq = ++actionSeq.current;
      setExportBusy(true);
      setExportError(null);
      try {
        const result = await ipc.exportTaskAuditJsonl(
          selectedSessionId,
          null,
          DEFAULT_CHAIN_LIMIT,
          trimmed
        );
        if (actionSeq.current === seq) {
          setLastExport(result);
        }
        return result;
      } catch (e) {
        if (actionSeq.current === seq) {
          setExportError(describeError(e));
        }
        return null;
      } finally {
        if (actionSeq.current === seq) {
          setExportBusy(false);
        }
      }
    },
    [selectedSessionId, t]
  );

  const clearExportError = useCallback(() => setExportError(null), []);

  return {
    sessions,
    selectedSessionId,
    selectSession,
    chain,
    state,
    error,
    exportBusy,
    exportError,
    clearExportError,
    lastExport,
    exportChain,
  };
}
