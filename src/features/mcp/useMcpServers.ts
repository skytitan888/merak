// SPDX-License-Identifier: MIT

/**
 * MCP server 数据 hook（E5S4）。
 *
 * 单一数据源：列表来自 `ipc.listMcpServers`（配置 + 实时状态 + 工具数），
 * `mcpStatusEvent` 事件就地更新受影响 server 的状态（不整列重拉，避免工具列表闪烁）。
 * 设计约束（对齐 useChat）：
 * - 所有写操作经 `ipc` 强类型命令；非 Tauri 环境由 ipc Proxy 抛可诊断错误，转为可展示状态。
 * - 事件回调经 useEvent 的 ref 拿最新实现，无过期闭包；状态更新全用函数式 setState。
 * - 连接/断开/CRUD 后调用 refresh() 收敛权威视图（事件只负责实时连通态）。
 */
import { useCallback, useEffect, useRef, useState } from 'react';

import { useEvent } from '../../lib/events/useEvent';
import { ipc, isTauriRuntime } from '../../lib/ipc';
import type { McpServerView, McpStatusEvent } from '../../lib/ipc';

export type McpLoadState = 'loading' | 'ready' | 'error';

export interface UseMcpServersResult {
  servers: McpServerView[];
  state: McpLoadState;
  error: string | null;
  /** 正在动作的单卡 id（null 表示无单卡动作）。 */
  busyId: string | null;
  /** "全部连接"进行中标志，与 busyId 互斥。 */
  busyAll: boolean;
  refresh: () => Promise<void>;
  /** 动作返回 true 表示成功、false 表示失败（失败文案在 actionError）。 */
  connect: (serverId: string) => Promise<boolean>;
  disconnect: (serverId: string) => Promise<boolean>;
  connectAll: () => Promise<boolean>;
  remove: (serverId: string) => Promise<boolean>;
  /** 动作失败时的最新错误（下一个动作开始时清空）。 */
  actionError: string | null;
  clearActionError: () => void;
}

const OUTSIDE_TAURI_HINT =
  'Native bridge unavailable. Run `pnpm tauri:dev`; plain browser preview has no IPC.';

function describeError(e: unknown): string {
  const appError = e as { code?: string; message?: string };
  return appError.message ?? appError.code ?? String(e);
}

export function useMcpServers(): UseMcpServersResult {
  const [servers, setServers] = useState<McpServerView[]>([]);
  const [state, setState] = useState<McpLoadState>('loading');
  const [error, setError] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const [busyId, setBusyId] = useState<string | null>(null);
  const [busyAll, setBusyAll] = useState(false);

  // 并发动作守卫：仅在本 ref 仍是最新动作时回写 busy，避免慢动作覆盖新动作的按钮态。
  const actionSeq = useRef(0);

  const refresh = useCallback(async (): Promise<void> => {
    // 非 Tauri：ipc Proxy 会抛可诊断错误，统一在 catch 收敛为 error 状态。
    try {
      const views = await ipc.listMcpServers();
      setServers(views);
      setState('ready');
      setError(null);
    } catch (e) {
      setState('error');
      setError(describeError(e));
    }
  }, []);

  // 首载一次（异步 effect，setState 均在 await 之后的回调里，不产生级联渲染）；
  // 之后的实时状态由事件负责，不轮询。
  useEffect(() => {
    let cancelled = false;
    async function load(): Promise<void> {
      try {
        const views = await ipc.listMcpServers();
        if (!cancelled) {
          setServers(views);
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
    void load();
    return () => {
      cancelled = true;
    };
  }, []);

  // 实时连通态：只就地更新匹配 server 的状态，工具数保持上一次权威列表的值。
  useEvent('mcpStatusEvent', (payload: McpStatusEvent) => {
    const next = payload.status as McpServerView['status'];
    setServers((prev) => prev.map((s) => (s.id === payload.serverId ? { ...s, status: next } : s)));
  });

  /** 跑一个带 busy 标记与统一错误收敛的动作；成功返回 true。 */
  const runAction = useCallback(
    async (isAll: boolean, token: string, fn: () => Promise<unknown>): Promise<boolean> => {
      if (!isTauriRuntime()) {
        setActionError(OUTSIDE_TAURI_HINT);
        return false;
      }
      const seq = ++actionSeq.current;
      setBusyAll(isAll);
      setBusyId(isAll ? null : token);
      setActionError(null);
      let ok = true;
      try {
        await fn();
      } catch (e) {
        ok = false;
        setActionError(describeError(e));
      } finally {
        if (actionSeq.current === seq) {
          setBusyAll(false);
          setBusyId(null);
        }
      }
      // 无论成败都重拉，收敛状态/工具数（事件可能未覆盖命令级失败）。
      await refresh();
      return ok;
    },
    [refresh]
  );

  const connect = useCallback(
    (serverId: string) => runAction(false, serverId, () => ipc.connectMcpServer(serverId)),
    [runAction]
  );

  const disconnect = useCallback(
    (serverId: string) => runAction(false, serverId, () => ipc.disconnectMcpServer(serverId)),
    [runAction]
  );

  const connectAll = useCallback(
    () => runAction(true, 'all', () => ipc.connectAllMcpServers()),
    [runAction]
  );

  const remove = useCallback(
    (serverId: string) => runAction(false, serverId, () => ipc.deleteMcpServer(serverId)),
    [runAction]
  );

  const clearActionError = useCallback(() => setActionError(null), []);

  return {
    servers,
    state,
    error,
    busyId,
    busyAll,
    refresh,
    connect,
    disconnect,
    connectAll,
    remove,
    actionError,
    clearActionError,
  };
}
