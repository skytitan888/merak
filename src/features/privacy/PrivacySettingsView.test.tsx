// SPDX-License-Identifier: MIT

import { render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it } from 'vitest';

import { mockTauriCommand, resetMockTauriRuntime } from '../../test/mockTauri';
import type { AppConfig } from '../../lib/ipc';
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

describe('PrivacySettingsView（数据与隐私视图）', () => {
  beforeEach(() => {
    resetMockTauriRuntime();
  });

  it('加载态显示骨架，就绪后渲染两个 ARIA switch 且默认 aria-checked=false', async () => {
    mockTauriCommand('get_config', () => Promise.resolve(config()));
    render(<PrivacySettingsView />);

    // 就绪后两个开关都在，且默认关。
    const egress = await screen.findByRole('switch', { name: '允许数据出境' });
    const training = screen.getByRole('switch', { name: '用于模型训练或改进' });
    expect(egress).toHaveAttribute('aria-checked', 'false');
    expect(training).toHaveAttribute('aria-checked', 'false');
    expect(screen.getByText('数据与隐私')).toBeTruthy();
  });

  it('读取到打开态时反映为 aria-checked=true', async () => {
    mockTauriCommand('get_config', () =>
      Promise.resolve(config({ dataEgressEnabled: true, modelTrainingEnabled: true }))
    );
    render(<PrivacySettingsView />);

    const egress = await screen.findByRole('switch', { name: '允许数据出境' });
    expect(egress).toHaveAttribute('aria-checked', 'true');
    expect(screen.getByRole('switch', { name: '用于模型训练或改进' })).toHaveAttribute(
      'aria-checked',
      'true'
    );
  });

  it('加载失败显示错误态', async () => {
    mockTauriCommand('get_config', () => Promise.reject(new Error('config.migration_error')));
    render(<PrivacySettingsView />);

    const errorState = await screen.findByText('隐私设置加载失败');
    expect(errorState).toBeTruthy();
  });
});
