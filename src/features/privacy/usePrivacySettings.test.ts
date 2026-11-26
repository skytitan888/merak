// SPDX-License-Identifier: MIT

import { act, renderHook, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it } from 'vitest';

import { getTauriCalls, mockTauriCommand, resetMockTauriRuntime } from '../../test/mockTauri';
import type { AppConfig } from '../../lib/ipc';
import { usePrivacySettings } from './usePrivacySettings';

function config(overrides: Partial<AppConfig> = {}): AppConfig {
  return {
    schemaVersion: 3,
    telemetryEnabled: false,
    approvalMode: 'strict',
    activeProviderId: null,
    theme: 'system',
    trustedTools: [],
    dataEgressEnabled: false,
    modelTrainingEnabled: false,
    ...overrides,
  };
}

describe('usePrivacySettings（隐私合规开关）', () => {
  beforeEach(() => {
    resetMockTauriRuntime();
  });

  it('首载读取配置并暴露两个默认关闭的开关', async () => {
    mockTauriCommand('get_config', () =>
      Promise.resolve(config({ dataEgressEnabled: true, modelTrainingEnabled: false }))
    );

    const { result } = renderHook(() => usePrivacySettings());

    await waitFor(() => {
      expect(result.current.state).toBe('ready');
    });
    expect(result.current.dataEgressEnabled).toBe(true);
    expect(result.current.modelTrainingEnabled).toBe(false);
    expect(result.current.saving).toBe(false);
  });

  it('写数据出境开关时携带两元组并以后端返回为权威值', async () => {
    mockTauriCommand('get_config', () => Promise.resolve(config()));
    mockTauriCommand('update_privacy_toggles', (args) => {
      const input = args as {
        input: { dataEgressEnabled: boolean; modelTrainingEnabled: boolean };
      };
      return Promise.resolve(
        config({
          dataEgressEnabled: input.input.dataEgressEnabled,
          modelTrainingEnabled: input.input.modelTrainingEnabled,
        })
      );
    });

    const { result } = renderHook(() => usePrivacySettings());
    await waitFor(() => {
      expect(result.current.state).toBe('ready');
    });

    let ok = false;
    await act(async () => {
      ok = await result.current.setToggle('dataEgress', true);
    });

    expect(ok).toBe(true);
    const calls = getTauriCalls('update_privacy_toggles');
    expect(calls).toHaveLength(1);
    expect(calls[0]?.args?.input).toEqual({
      dataEgressEnabled: true,
      modelTrainingEnabled: false,
    });
    expect(result.current.dataEgressEnabled).toBe(true);
    expect(result.current.modelTrainingEnabled).toBe(false);
  });

  it('写训练开关时保留数据出境现值，失败回退旧值并暴露错误', async () => {
    mockTauriCommand('get_config', () =>
      Promise.resolve(config({ dataEgressEnabled: true, modelTrainingEnabled: false }))
    );
    mockTauriCommand('update_privacy_toggles', () => Promise.reject(new Error('config.io_error')));

    const { result } = renderHook(() => usePrivacySettings());
    await waitFor(() => {
      expect(result.current.state).toBe('ready');
    });

    let ok = true;
    await act(async () => {
      ok = await result.current.setToggle('modelTraining', true);
    });

    expect(ok).toBe(false);
    const calls = getTauriCalls('update_privacy_toggles');
    expect(calls[0]?.args?.input).toEqual({
      dataEgressEnabled: true,
      modelTrainingEnabled: true,
    });
    // 后端拒绝：本地保持旧值。
    expect(result.current.modelTrainingEnabled).toBe(false);
    expect(result.current.saveError).toContain('config.io_error');

    act(() => {
      result.current.clearSaveError();
    });
    expect(result.current.saveError).toBeNull();
  });
});
