// SPDX-License-Identifier: MIT

/**
 * 会话列表数据 hook（E4S5）。
 *
 * 单一数据源：摘要列表来自 `ipc.listSessions`（含消息计数、最近活动倒序），
 * 标题本地搜索以 `LIKE` 子串参数下推到 SQLite（M0 实现，100+ 会话性能验证挂 M1）。
 * 设计约束（对齐 useMcpServers）：
 * - 所有写操作经 `ipc` 强类型命令；非 Tauri 环境由 ipc Proxy 抛可诊断错误，转为可展示状态。
 * - 动作后调用 refresh() 收敛权威视图；首载异步 effect + cancelled 标志，禁止同步 setState。
 * - 写动作经 runAction 统一 busy/actionError 收敛，成功与否都重拉，避免视图与库漂移。
 */
import { useCallback, useEffect, useRef, useState } from 'react';

import { ipc, isTauriRuntime } from '../../lib/ipc';
import type { SessionArchiveScopeDto, SessionSummary } from '../../lib/ipc';

export type SessionLoadState = 'loading' | 'ready' | 'error';

export interface UseSessionsResult {
  sessions: SessionSummary[];
  state: SessionLoadState;
  error: string | null;
  /** 正在动作的会话 id（null 表示无单卡动作）。 */
  busyId: string | null;
  /** "新建会话"进行中标志，与 busyId 互斥。 */
  busyCreate: boolean;
  /** 动作失败时的最新错误（下一个动作开始时清空）。 */
  actionError: string | null;
  clearActionError: () => void;
  /** 重拉列表（query 为当前搜索词，空串等同全量）。 */
  refresh: () => Promise<void>;
  /** 新建会话，返回新会话 id；失败返回 null。 */
  create: (title?: string) => Promise<string | null>;
  rename: (sessionId: string, title: string) => Promise<boolean>;
  remove: (sessionId: string) => Promise<boolean>;
  /** 软删除：归档（不删数据），归档后从默认列表消失。 */
  archive: (sessionId: string) => Promise<boolean>;
  /** 从归档恢复为活跃会话。 */
  restore: (sessionId: string) => Promise<boolean>;
  /** 当前列表的归档范围（默认仅活跃会话）。 */
  archiveScope: SessionArchiveScopeDto;
  /** 切换归档范围并重拉。 */
  setArchiveScope: (scope: SessionArchiveScopeDto) => void;
  /** 设置搜索词（受控于父组件，hook 内部去抖下推）。 */
  setQuery: (query: string) => void;
  query: string;
}

const OUTSIDE_TAURI_HINT =
  'Native bridge unavailable. Run `pnpm tauri:dev`; plain browser preview has no IPC.';

function describeError(e: unknown): string {
  const appError = e as { code?: string; message?: string };
  return appError.message ?? appError.code ?? String(e);
}

export function useSessions(): UseSessionsResult {
  const [sessions, setSessions] = useState<SessionSummary[]>([]);
  const [state, setState] = useState<SessionLoadState>('loading');
  const [error, setError] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const [busyId, setBusyId] = useState<string | null>(null);
  const [busyCreate, setBusyCreate] = useState(false);
  const [query, setQueryState] = useState('');
  const [archiveScope, setArchiveScopeState] = useState<SessionArchiveScopeDto>('active');

  // 并发动作守卫：仅在本 ref 仍是最新动作时回写 busy，避免慢动作覆盖新动作的按钮态。
  const actionSeq = useRef(0);
  // 搜索去抖计时器与最新查询词，避免每次按键都打一条 SQL。
  const debounceRef = useRef<number | null>(null);
  const queryRef = useRef('');
  // 归档范围随 load 读取；切换范围立即重拉（不去抖，与搜索词分离）。
  const scopeRef = useRef<SessionArchiveScopeDto>('active');

  const load = useCallback(async (search: string): Promise<void> => {
    try {
      const trimmed = search.trim();
      const rows = await ipc.listSessions(trimmed === '' ? null : trimmed, scopeRef.current);
      setSessions(rows);
      setState('ready');
      setError(null);
    } catch (e) {
      setState('error');
      setError(describeError(e));
    }
  }, []);

  const refresh = useCallback(() => load(queryRef.current), [load]);

  // 首载一次（异步 effect，setState 均在 await 之后，配 cancelled 清理）。
  useEffect(() => {
    let cancelled = false;
    async function initial(): Promise<void> {
      try {
        const rows = await ipc.listSessions(null, scopeRef.current);
        if (!cancelled) {
          setSessions(rows);
          setState('ready');
          setError(null);
        }
      } catch (e) {
        if (!cancelled) {
          setState('error');
          setError(describeError(e));
        }
      }
    }
    void initial();
    return () => {
      cancelled = true;
      if (debounceRef.current !== null) {
        window.clearTimeout(debounceRef.current);
      }
    };
  }, []);

  const setArchiveScope = useCallback(
    (scope: SessionArchiveScopeDto): void => {
      if (scopeRef.current === scope) {
        return;
      }
      scopeRef.current = scope;
      setArchiveScopeState(scope);
      void load(queryRef.current);
    },
    [load]
  );

  const setQuery = useCallback(
    (next: string): void => {
      setQueryState(next);
      queryRef.current = next;
      if (debounceRef.current !== null) {
        window.clearTimeout(debounceRef.current);
      }
      debounceRef.current = window.setTimeout(() => {
        void load(next);
      }, 200);
    },
    [load]
  );

  /** 跑一个带 busy 标记与统一错误收敛的动作；成功返回 true。 */
  const runAction = useCallback(
    async (token: string, isCreate: boolean, fn: () => Promise<unknown>): Promise<boolean> => {
      if (!isTauriRuntime()) {
        setActionError(OUTSIDE_TAURI_HINT);
        return false;
      }
      const seq = ++actionSeq.current;
      setBusyCreate(isCreate);
      setBusyId(isCreate ? null : token);
      setActionError(null);
      let ok = true;
      try {
        await fn();
      } catch (e) {
        ok = false;
        setActionError(describeError(e));
      } finally {
        if (actionSeq.current === seq) {
          setBusyCreate(false);
          setBusyId(null);
        }
      }
      await refresh();
      return ok;
    },
    [refresh]
  );

  const create = useCallback(
    async (title?: string): Promise<string | null> => {
      if (!isTauriRuntime()) {
        setActionError(OUTSIDE_TAURI_HINT);
        return null;
      }
      const seq = ++actionSeq.current;
      setBusyCreate(true);
      setActionError(null);
      let createdId: string | null = null;
      try {
        const summary = await ipc.createSession(title && title.trim() !== '' ? title.trim() : null);
        createdId = summary.id;
      } catch (e) {
        setActionError(describeError(e));
      } finally {
        if (actionSeq.current === seq) {
          setBusyCreate(false);
        }
      }
      await refresh();
      return createdId;
    },
    [refresh]
  );

  const rename = useCallback(
    (sessionId: string, title: string): Promise<boolean> =>
      runAction(sessionId, false, () => ipc.renameSession(sessionId, title)),
    [runAction]
  );

  const remove = useCallback(
    (sessionId: string): Promise<boolean> =>
      runAction(sessionId, false, () => ipc.deleteSession(sessionId)),
    [runAction]
  );

  // 归档/恢复走同一 runAction 收敛（busy/错误/refresh），数据不删、仅切 archived 标记。
  const archive = useCallback(
    (sessionId: string): Promise<boolean> =>
      runAction(sessionId, false, () => ipc.archiveSession(sessionId)),
    [runAction]
  );

  const restore = useCallback(
    (sessionId: string): Promise<boolean> =>
      runAction(sessionId, false, () => ipc.restoreSession(sessionId)),
    [runAction]
  );

  const clearActionError = useCallback(() => setActionError(null), []);

  return {
    sessions,
    state,
    error,
    busyId,
    busyCreate,
    actionError,
    clearActionError,
    refresh,
    create,
    rename,
    remove,
    archive,
    restore,
    archiveScope,
    setArchiveScope,
    setQuery,
    query,
  };
}
