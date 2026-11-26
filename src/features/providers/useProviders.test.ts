// SPDX-License-Identifier: MIT

import { act, renderHook, waitFor } from '@testing-library/react';
import { describe, expect, it } from 'vitest';

import { getTauriCalls, mockTauriCommand } from '../../test/mockTauri';
import type { AppConfig, ProviderInfo } from '../../lib/ipc';
import { useProviders } from './useProviders';

function provider(id: string): ProviderInfo {
  return {
    id,
    kind: 'openai_compatible',
    displayName: `Provider ${id}`,
    baseUrl: null,
    defaultModel: null,
    hasSecret: true,
  };
}

function config(activeProviderId: string | null): AppConfig {
  return {
    schemaVersion: 1,
    telemetryEnabled: false,
    approvalMode: 'strict',
    activeProviderId,
    theme: 'dark',
  };
}

describe('useProviders 激活态（IPC 替身驱动）', () => {
  it('首载合并 list_providers 与 get_config，回填激活 id', async () => {
    mockTauriCommand('list_providers', (): ProviderInfo[] => [provider('p1'), provider('p2')]);
    mockTauriCommand('get_config', (): AppConfig => config('p2'));

    const { result } = renderHook(() => useProviders());

    await waitFor(() => expect(result.current.state).toBe('ready'));
    expect(result.current.providers).toHaveLength(2);
    expect(result.current.activeProviderId).toBe('p2');
    expect(result.current.activeSwitching).toBe(false);
  });

  it('get_config 失败时降级为无激活（mock），不拖垮列表', async () => {
    mockTauriCommand('list_providers', (): ProviderInfo[] => [provider('p1')]);
    mockTauriCommand('get_config', () => {
      throw new Error('config missing');
    });

    const { result } = renderHook(() => useProviders());

    await waitFor(() => expect(result.current.state).toBe('ready'));
    expect(result.current.activeProviderId).toBeNull();
  });

  it('setActive 下推 set_active_provider 并在 refresh 后收敛激活态', async () => {
    mockTauriCommand('list_providers', (): ProviderInfo[] => [provider('p1')]);
    // 首载无激活；动作后 refresh 读到新激活。
    let current = config(null);
    mockTauriCommand('get_config', (): AppConfig => current);
    mockTauriCommand('set_active_provider', (args?: Record<string, unknown>): AppConfig => {
      current = config((args?.providerId as string | null) ?? null);
      return current;
    });

    const { result } = renderHook(() => useProviders());
    await waitFor(() => expect(result.current.state).toBe('ready'));
    expect(result.current.activeProviderId).toBeNull();

    const ok = await act(async () => result.current.setActive('p1'));
    expect(ok).toBe(true);

    const calls = getTauriCalls('set_active_provider');
    expect(calls[calls.length - 1]?.args).toEqual({ providerId: 'p1' });
    await waitFor(() => expect(result.current.activeProviderId).toBe('p1'));
    expect(result.current.activeSwitching).toBe(false);

    // 显式切回 mock：传 null 清除激活。
    await act(async () => {
      await result.current.setActive(null);
    });
    const clearCalls = getTauriCalls('set_active_provider');
    expect(clearCalls[clearCalls.length - 1]?.args).toEqual({ providerId: null });
    await waitFor(() => expect(result.current.activeProviderId).toBeNull());
  });

  it('setActive 命令失败时返回 false 且暴露 actionError', async () => {
    mockTauriCommand('list_providers', (): ProviderInfo[] => [provider('p1')]);
    mockTauriCommand('get_config', (): AppConfig => config(null));
    mockTauriCommand('set_active_provider', () => {
      throw new Error('provider.not_found');
    });

    const { result } = renderHook(() => useProviders());
    await waitFor(() => expect(result.current.state).toBe('ready'));

    let ok = true;
    await act(async () => {
      ok = await result.current.setActive('ghost');
    });
    expect(ok).toBe(false);
    expect(result.current.actionError).toContain('provider.not_found');
    expect(result.current.activeSwitching).toBe(false);
  });
});
