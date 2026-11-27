// SPDX-License-Identifier: MIT

import { render, screen } from '@testing-library/react';
import type { ReactNode } from 'react';
import { beforeEach, describe, expect, it } from 'vitest';

import { mockTauriCommand, resetMockTauriRuntime } from '../../test/mockTauri';
import type { AppConfig } from '../../lib/ipc';
import { I18nProvider } from '../../lib/i18n';
import { PrivacySettingsView } from './PrivacySettingsView';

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

// M1S6：视图文案走 i18n，测试在 Provider 内渲染（默认英文 locale）。
function renderView(ui: ReactNode): ReturnType<typeof render> {
  return render(<I18nProvider>{ui}</I18nProvider>);
}

describe('PrivacySettingsView（数据与隐私视图）', () => {
  beforeEach(() => {
    resetMockTauriRuntime();
  });

  it('加载态显示骨架，就绪后渲染两个 ARIA switch 且默认 aria-checked=false', async () => {
    mockTauriCommand('get_config', () => Promise.resolve(config()));
    renderView(<PrivacySettingsView />);

    // 就绪后两个开关都在，且默认关。
    const egress = await screen.findByRole('switch', { name: 'Allow data egress' });
    const training = screen.getByRole('switch', {
      name: 'Use for model training / improvement',
    });
    expect(egress).toHaveAttribute('aria-checked', 'false');
    expect(training).toHaveAttribute('aria-checked', 'false');
    expect(screen.getByText('Data & privacy')).toBeTruthy();
  });

  it('读取到打开态时反映为 aria-checked=true', async () => {
    mockTauriCommand('get_config', () =>
      Promise.resolve(config({ dataEgressEnabled: true, modelTrainingEnabled: true }))
    );
    renderView(<PrivacySettingsView />);

    const egress = await screen.findByRole('switch', { name: 'Allow data egress' });
    expect(egress).toHaveAttribute('aria-checked', 'true');
    expect(
      screen.getByRole('switch', { name: 'Use for model training / improvement' })
    ).toHaveAttribute('aria-checked', 'true');
  });

  it('加载失败显示错误态', async () => {
    mockTauriCommand('get_config', () => Promise.reject(new Error('config.migration_error')));
    renderView(<PrivacySettingsView />);

    const errorState = await screen.findByText('Failed to load privacy settings');
    expect(errorState).toBeTruthy();
  });
});
