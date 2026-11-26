// SPDX-License-Identifier: MIT

/**
 * Provider 数据 hook（E4S2）。
 *
 * 单一数据源：列表来自 `ipc.listProviders`（配置 + vault 是否有 key 的布尔态，绝不回明文）。
 * 与 useMcpServers 的差异：provider 没有后台连通状态事件，状态由显式动作（连接测试、
 * 模型拉取、CRUD）驱动，动作后统一 refresh() 收敛权威视图。
 *
 * 设计约束（对齐 useChat/useMcpServers）：
 * - 所有写操作经 `ipc` 强类型命令；非 Tauri 环境由 ipc Proxy 抛可诊断错误，转成可展示状态。
 * - 首载用异步 effect（setState 全在 await 之后），避免 react-hooks set-state-in-effect。
 * - 特殊标记拆独立 boolean（busyAll/busyId），不做 `string | 'all'` 冗余联合。
 */
import { useCallback, useEffect, useRef, useState } from 'react';

import { ipc, isTauriRuntime } from '../../lib/ipc';
import type { ConnectionTestResult, ProviderInfo, ProviderModel } from '../../lib/ipc';

export type ProviderLoadState = 'loading' | 'ready' | 'error';

export interface UseProvidersResult {
  providers: ProviderInfo[];
  state: ProviderLoadState;
  error: string | null;
  /** 当前激活的对话 provider id（null=回落内置 mock）。 */
  activeProviderId: string | null;
  /** 激活/清除激活动作进行中（所有卡片禁用切换）。 */
  activeSwitching: boolean;
  /** 正在动作的 provider id（null 表示无单卡动作）。 */
  busyId: string | null;
  /** 列表级动作（首载/新建后刷新）进行中标志，与 busyId 互斥。 */
  busyAll: boolean;
  /** 最近一次动作失败文案（下个动作开始时清空）。 */
  actionError: string | null;
  clearActionError: () => void;
  refresh: () => Promise<void>;
  create: (input: ProviderInputShape) => Promise<boolean>;
  update: (input: ProviderInputShape) => Promise<boolean>;
  remove: (providerId: string) => Promise<boolean>;
  /** 设为当前对话 provider；传 null 清除激活、回落 mock。成功返回 true。 */
  setActive: (providerId: string | null) => Promise<boolean>;
  testConnection: (providerId: string) => Promise<ConnectionTestResult | null>;
  listModels: (providerId: string) => Promise<ProviderModel[] | null>;
}

/** 写路径入参形状（对齐生成的 ProviderInput；api_key 仅创建/轮换时携带）。 */
export interface ProviderInputShape {
  id: string;
  displayName: string;
  kind: ProviderInfo['kind'];
  baseUrl?: string | null;
  defaultModel?: string | null;
  apiKey?: string | null;
}

const OUTSIDE_TAURI_HINT =
  'Native bridge unavailable. Run `pnpm tauri:dev`; plain browser preview has no IPC.';

function describeError(e: unknown): string {
  const appError = e as { code?: string; message?: string };
  return appError.message ?? appError.code ?? String(e);
}

export function useProviders(): UseProvidersResult {
  const [providers, setProviders] = useState<ProviderInfo[]>([]);
  const [state, setState] = useState<ProviderLoadState>('loading');
  const [error, setError] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const [busyId, setBusyId] = useState<string | null>(null);
  const [busyAll, setBusyAll] = useState(false);
  // 激活 provider 与列表分开持有：它来自应用配置（config.json），与 provider CRUD 不同源。
  const [activeProviderId, setActiveProviderId] = useState<string | null>(null);
  // 激活切换独立 busy：runAction 的 isAll 分支会清空 busyId，无法承载 'active' 标记。
  const [activeSwitching, setActiveSwitching] = useState(false);

  // 并发动作守卫：仅最新动作可回写 busy，避免慢动作覆盖新动作按钮态。
  const actionSeq = useRef(0);

  const refresh = useCallback(async (): Promise<void> => {
    try {
      // 列表与激活态并发取，互不阻塞；激活读取失败按"无激活（mock）"降级而非整页报错。
      const [views, config] = await Promise.all([
        ipc.listProviders(),
        ipc.getConfig().catch(() => null),
      ]);
      setProviders(views);
      setActiveProviderId(config?.activeProviderId ?? null);
      setState('ready');
      setError(null);
    } catch (e) {
      setState('error');
      setError(describeError(e));
    }
  }, []);

  // 首载一次（异步 effect，setState 均在 await 之后）；之后靠动作后 refresh 收敛。
  useEffect(() => {
    let cancelled = false;
    async function load(): Promise<void> {
      try {
        const [views, config] = await Promise.all([
          ipc.listProviders(),
          ipc.getConfig().catch(() => null),
        ]);
        if (!cancelled) {
          setProviders(views);
          setActiveProviderId(config?.activeProviderId ?? null);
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

  /** 带 busy 标记与统一错误收敛的动作；成功返回 true。 */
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
      await refresh();
      return ok;
    },
    [refresh]
  );

  const create = useCallback(
    (input: ProviderInputShape) => runAction(true, 'create', () => ipc.createProvider(input)),
    [runAction]
  );

  const update = useCallback(
    (input: ProviderInputShape) => runAction(true, input.id, () => ipc.updateProvider(input)),
    [runAction]
  );

  const remove = useCallback(
    (providerId: string) => runAction(false, providerId, () => ipc.deleteProvider(providerId)),
    [runAction]
  );

  // 激活/取消激活：独立 busy 标记，成功后 refresh 同时收敛列表与激活态。
  // 后端在删除激活 provider 时会自动清空激活，setActive(null) 仅用于显式"切回 mock"。
  const setActive = useCallback(
    async (providerId: string | null): Promise<boolean> => {
      if (!isTauriRuntime()) {
        setActionError(OUTSIDE_TAURI_HINT);
        return false;
      }
      const seq = ++actionSeq.current;
      setActiveSwitching(true);
      setActionError(null);
      let ok = true;
      try {
        await ipc.setActiveProvider(providerId);
      } catch (e) {
        ok = false;
        setActionError(describeError(e));
      } finally {
        if (actionSeq.current === seq) {
          setActiveSwitching(false);
        }
      }
      await refresh();
      return ok;
    },
    [refresh]
  );

  // 连接测试与模型拉取是只读探测：失败不抛，返回结构化结果/null 供 UI 展示。
  const testConnection = useCallback(
    async (providerId: string): Promise<ConnectionTestResult | null> => {
      if (!isTauriRuntime()) {
        setActionError(OUTSIDE_TAURI_HINT);
        return null;
      }
      const seq = ++actionSeq.current;
      setBusyId(providerId);
      setActionError(null);
      try {
        return await ipc.testProviderConnection(providerId);
      } catch (e) {
        setActionError(describeError(e));
        return null;
      } finally {
        if (actionSeq.current === seq) {
          setBusyId(null);
        }
      }
    },
    []
  );

  const listModels = useCallback(async (providerId: string): Promise<ProviderModel[] | null> => {
    if (!isTauriRuntime()) {
      setActionError(OUTSIDE_TAURI_HINT);
      return null;
    }
    try {
      return await ipc.listProviderModels(providerId);
    } catch (e) {
      setActionError(describeError(e));
      return null;
    }
  }, []);

  const clearActionError = useCallback(() => setActionError(null), []);

  return {
    providers,
    state,
    error,
    activeProviderId,
    activeSwitching,
    busyId,
    busyAll,
    actionError,
    clearActionError,
    refresh,
    create,
    update,
    remove,
    setActive,
    testConnection,
    listModels,
  };
}
