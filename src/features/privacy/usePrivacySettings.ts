// SPDX-License-Identifier: MIT

/**
 * 隐私合规开关 hook（M1S31）。
 *
 * 单一数据源是 AppConfig 的两个隐私字段（dataEgressEnabled/modelTrainingEnabled），
 * 默认全关（本地优先、默认不进训练）。读走 `ipc.getConfig`，写走专用窄命令
 * `ipc.updatePrivacyToggles`（后端落 config_update 审计，禁止前端整体替换配置伪造版本号）。
 * 设计约束（对齐 useAuditChain/useSessions）：
 * - 首载异步 effect + cancelled 标志，禁止 effect 体同步 setState；
 * - 写动作经统一 busy/actionError 收敛，乐观更新前先确认 IPC 成功；
 * - 非 Tauri 环境由 ipc Proxy 抛可诊断错误，转可展示状态。
 */
import { useCallback, useEffect, useRef, useState } from 'react';

import { ipc } from '../../lib/ipc';
import type { AppConfig } from '../../lib/ipc';

export type PrivacyLoadState = 'loading' | 'ready' | 'error';

const OUTSIDE_TAURI_HINT =
  'Native bridge unavailable. Run `pnpm tauri:dev`; plain browser preview has no IPC.';

function describeError(e: unknown): string {
  const appError = e as { code?: string; message?: string };
  return appError.message ?? appError.code ?? String(e);
}

export interface UsePrivacySettingsResult {
  state: PrivacyLoadState;
  error: string | null;
  /** 遥测开关（默认 false，只读暴露给隐私徽章，本视图不提供切换）。 */
  telemetryEnabled: boolean;
  /** 允许数据出境（默认 false）。 */
  dataEgressEnabled: boolean;
  /** 允许本地数据用于模型训练/改进（默认 false）。 */
  modelTrainingEnabled: boolean;
  /** 写命令进行中（禁用两个开关防并发竞态）。 */
  saving: boolean;
  saveError: string | null;
  clearSaveError: () => void;
  /** 写单个开关；成功返回 true，失败返回 false 并保留旧值。 */
  setToggle: (key: 'dataEgress' | 'modelTraining', next: boolean) => Promise<boolean>;
}

export function usePrivacySettings(): UsePrivacySettingsResult {
  const [state, setState] = useState<PrivacyLoadState>('loading');
  const [error, setError] = useState<string | null>(null);
  const [telemetryEnabled, setTelemetryEnabled] = useState(false);
  const [dataEgressEnabled, setDataEgressEnabled] = useState(false);
  const [modelTrainingEnabled, setModelTrainingEnabled] = useState(false);
  const [saving, setSaving] = useState(false);
  const [saveError, setSaveError] = useState<string | null>(null);
  const actionSeq = useRef(0);

  useEffect(() => {
    let cancelled = false;
    async function load(): Promise<void> {
      try {
        const config: AppConfig = await ipc.getConfig();
        if (cancelled) return;
        setTelemetryEnabled(config.telemetryEnabled ?? false);
        setDataEgressEnabled(config.dataEgressEnabled ?? false);
        setModelTrainingEnabled(config.modelTrainingEnabled ?? false);
        setState('ready');
        setError(null);
      } catch (e) {
        if (cancelled) return;
        setError(describeError(e));
        setState('error');
      }
    }
    void load();
    return () => {
      cancelled = true;
    };
  }, []);

  const setToggle = useCallback(
    async (key: 'dataEgress' | 'modelTraining', next: boolean): Promise<boolean> => {
      const seq = ++actionSeq.current;
      // 以当前 state 计算另一开关的现值，写后端权威两元组。
      const nextEgress = key === 'dataEgress' ? next : dataEgressEnabled;
      const nextTraining = key === 'modelTraining' ? next : modelTrainingEnabled;
      setSaving(true);
      setSaveError(null);
      try {
        const updated = await ipc.updatePrivacyToggles({
          dataEgressEnabled: nextEgress,
          modelTrainingEnabled: nextTraining,
        });
        if (actionSeq.current !== seq) return false;
        setDataEgressEnabled(updated.dataEgressEnabled ?? false);
        setModelTrainingEnabled(updated.modelTrainingEnabled ?? false);
        return true;
      } catch (e) {
        if (actionSeq.current === seq) {
          const message = describeError(e);
          setSaveError(message === OUTSIDE_TAURI_HINT ? OUTSIDE_TAURI_HINT : message);
        }
        return false;
      } finally {
        if (actionSeq.current === seq) {
          setSaving(false);
        }
      }
    },
    [dataEgressEnabled, modelTrainingEnabled]
  );

  const clearSaveError = useCallback(() => setSaveError(null), []);

  return {
    state,
    error,
    telemetryEnabled,
    dataEgressEnabled,
    modelTrainingEnabled,
    saving,
    saveError,
    clearSaveError,
    setToggle,
  };
}
