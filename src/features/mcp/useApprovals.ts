// SPDX-License-Identifier: MIT

/**
 * 待决审批 hook（M1S16）。
 *
 * 单一数据源：待决列表来自 `ipc.listPendingApprovals`（后端 oneshot 注册表的快照），
 * `approvalRequestEvent` 事件触发一次重拉收敛权威视图（事件本身只携带 requestId/action/target，
 * 完整元数据以列表命令为准，不在前端维护第二份状态）。
 * 设计约束（对齐 useMcpServers）：
 * - 所有写操作经 `ipc` 强类型命令；非 Tauri 环境由 ipc Proxy 抛错，这里收敛为可展示状态。
 * - 事件回调经 useEvent 的 ref 拿最新实现，无过期闭包；状态更新全用函数式/异步回调，不在 effect 体同步 setState。
 * - 裁决（Allow/Ask/Deny）后调用 refresh()，后端 resolve 移除条目即反映为列表缩短。
 */
import { useCallback, useEffect, useRef, useState } from 'react';

import { useEvent } from '../../lib/events/useEvent';
import { ipc, isTauriRuntime } from '../../lib/ipc';
import type { PendingApproval, PolicyDecision } from '../../lib/ipc';

export type ApprovalLoadState = 'loading' | 'ready' | 'error';

export interface UseApprovalsResult {
  pending: PendingApproval[];
  state: ApprovalLoadState;
  error: string | null;
  /** 正在裁决的请求 id（null 表示无裁决动作）。 */
  busyId: string | null;
  /** 裁决动作失败时的最新错误（下一个动作开始时清空）。 */
  actionError: string | null;
  clearActionError: () => void;
  refresh: () => Promise<void>;
  /** 提交人工裁决；返回 true 表示后端已受理，false 表示失败（文案在 actionError）。 */
  resolve: (requestId: string, decision: PolicyDecision) => Promise<boolean>;
  /** 「始终允许」授权（M1S15）：写入配置后本次调用仍按 allow 放行。 */
  grantTool: (serverId: string, tool: string) => Promise<boolean>;
  /** 撤销一条「始终允许」授权。 */
  revokeTool: (serverId: string, tool: string) => Promise<boolean>;
  /** 授权写操作进行中（与裁决 busyId 分源，避免互相覆盖按钮态）。 */
  grantBusy: boolean;
}

const OUTSIDE_TAURI_HINT =
  'Native bridge unavailable. Run `pnpm tauri:dev`; plain browser preview has no IPC.';

function describeError(e: unknown): string {
  const appError = e as { code?: string; message?: string };
  return appError.message ?? appError.code ?? String(e);
}

export function useApprovals(): UseApprovalsResult {
  const [pending, setPending] = useState<PendingApproval[]>([]);
  const [state, setState] = useState<ApprovalLoadState>('loading');
  const [error, setError] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const [busyId, setBusyId] = useState<string | null>(null);
  const [grantBusy, setGrantBusy] = useState(false);

  // 并发动作守卫：仅在本 ref 仍是最新动作时回写 busy，避免慢响应覆盖新动作的按钮态。
  const actionSeq = useRef(0);

  const refresh = useCallback(async (): Promise<void> => {
    try {
      const list = await ipc.listPendingApprovals();
      setPending(list);
      setState('ready');
      setError(null);
    } catch (e) {
      setState('error');
      setError(describeError(e));
    }
  }, []);

  // 首载一次（异步 effect，setState 均在 await 之后的回调里）；之后由事件驱动 refresh，不轮询。
  useEffect(() => {
    let cancelled = false;
    async function load(): Promise<void> {
      try {
        const list = await ipc.listPendingApprovals();
        if (!cancelled) {
          setPending(list);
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

  // 后端发布新的硬暂停审批请求时重拉；零参回调即可（useEvent 的载荷经 ref 分发，不强制消费）。
  useEvent('approvalRequestEvent', () => {
    void refresh();
  });

  const resolve = useCallback(
    async (requestId: string, decision: PolicyDecision): Promise<boolean> => {
      if (!isTauriRuntime()) {
        setActionError(OUTSIDE_TAURI_HINT);
        return false;
      }
      const seq = ++actionSeq.current;
      setBusyId(requestId);
      setActionError(null);
      let ok = true;
      try {
        await ipc.submitApprovalDecision(requestId, decision);
      } catch (e) {
        ok = false;
        setActionError(describeError(e));
      } finally {
        if (actionSeq.current === seq) {
          setBusyId(null);
        }
      }
      // 无论成败都重拉：成功则条目消失，失败（如 unknown_request）也与后端注册表对齐。
      await refresh();
      return ok;
    },
    [refresh]
  );

  const clearActionError = useCallback(() => setActionError(null), []);

  // 「始终允许」授权：写配置（M1S15 grant_trusted_tool），与裁决 busy 分源。
  // 授权后该非硬暂停工具在 Balanced/Strict 下都自动 Allow；硬暂停四动作不受授权影响。
  const grantTool = useCallback(async (serverId: string, tool: string): Promise<boolean> => {
    if (!isTauriRuntime()) {
      setActionError(OUTSIDE_TAURI_HINT);
      return false;
    }
    setGrantBusy(true);
    setActionError(null);
    let ok = true;
    try {
      await ipc.grantTrustedTool(serverId, tool);
    } catch (e) {
      ok = false;
      setActionError(describeError(e));
    } finally {
      setGrantBusy(false);
    }
    return ok;
  }, []);

  const revokeTool = useCallback(async (serverId: string, tool: string): Promise<boolean> => {
    if (!isTauriRuntime()) {
      setActionError(OUTSIDE_TAURI_HINT);
      return false;
    }
    setGrantBusy(true);
    setActionError(null);
    let ok = true;
    try {
      await ipc.revokeTrustedTool(serverId, tool);
    } catch (e) {
      ok = false;
      setActionError(describeError(e));
    } finally {
      setGrantBusy(false);
    }
    return ok;
  }, []);

  return {
    pending,
    state,
    error,
    busyId,
    actionError,
    clearActionError,
    refresh,
    resolve,
    grantTool,
    revokeTool,
    grantBusy,
  };
}
