// SPDX-License-Identifier: MIT

import { act, renderHook, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { I18nProvider, useI18n } from './I18nProvider';
import { resetMockTauriRuntime, mockTauriCommand } from '../../test/mockTauri';
import type { ReactNode } from 'react';

function wrapper({ children }: { children: ReactNode }): React.JSX.Element {
  return <I18nProvider>{children}</I18nProvider>;
}

describe('I18nProvider', () => {
  beforeEach(() => {
    resetMockTauriRuntime();
  });
  afterEach(() => {
    vi.restoreAllMocks();
    resetMockTauriRuntime();
  });

  it('defaults to English and translates via t()', () => {
    const { result } = renderHook(() => useI18n(), { wrapper });
    expect(result.current.locale).toBe('en');
    expect(result.current.t('nav.chat')).toBe('Chat');
  });

  it('loads the persisted locale from getConfig on mount', async () => {
    mockTauriCommand('get_config', () => ({ schemaVersion: 5, language: 'zh-CN' }));
    const { result } = renderHook(() => useI18n(), { wrapper });
    await waitFor(() => expect(result.current.locale).toBe('zh-CN'));
    expect(result.current.t('nav.chat')).toBe('对话');
  });

  it('normalizes an unsupported persisted locale back to English', async () => {
    mockTauriCommand('get_config', () => ({ schemaVersion: 5, language: 'fr-FR' }));
    const { result } = renderHook(() => useI18n(), { wrapper });
    await waitFor(() => expect(result.current.locale).toBe('en'));
  });

  it('changeLocale persists through setLanguage and applies without remount', async () => {
    mockTauriCommand('get_config', () => ({ schemaVersion: 5, language: 'en' }));
    // Bindings invoke('set_language', { input }); the mock handler receives the full args object.
    mockTauriCommand('set_language', (args) => ({
      schemaVersion: 5,
      language: (args?.input as { language: string } | undefined)?.language ?? 'en',
    }));
    const { result } = renderHook(() => useI18n(), { wrapper });
    await waitFor(() => expect(result.current.locale).toBe('en'));

    let ok = false;
    await act(async () => {
      ok = await result.current.changeLocale('zh-CN');
    });
    expect(ok).toBe(true);
    expect(result.current.locale).toBe('zh-CN');
    expect(result.current.t('common.retry')).toBe('重试');
  });

  it('keeps the old locale when the write fails', async () => {
    mockTauriCommand('get_config', () => ({ schemaVersion: 5, language: 'en' }));
    mockTauriCommand('set_language', () => {
      throw new Error('config.io_error');
    });
    const { result } = renderHook(() => useI18n(), { wrapper });
    await waitFor(() => expect(result.current.locale).toBe('en'));

    let ok = true;
    await act(async () => {
      ok = await result.current.changeLocale('zh-CN');
    });
    expect(ok).toBe(false);
    expect(result.current.locale).toBe('en');
  });
});
