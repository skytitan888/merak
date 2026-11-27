// SPDX-License-Identifier: MIT

import { render, screen } from '@testing-library/react';
import type { ReactNode } from 'react';
import { describe, expect, it } from 'vitest';

import { I18nProvider } from '../../lib/i18n';
import { PrivacyBadge } from './PrivacyBadge';

// 纯展示组件不读 IPC，但文案走 i18n，仍需在 Provider 内渲染（默认英文 locale）。
function renderBadge(ui: ReactNode): ReturnType<typeof render> {
  return render(<I18nProvider>{ui}</I18nProvider>);
}

describe('PrivacyBadge（隐私承诺徽章）', () => {
  it('默认全关时渲染三个安全态徽章（success）与英文文案', () => {
    renderBadge(
      <PrivacyBadge
        telemetryEnabled={false}
        dataEgressEnabled={false}
        modelTrainingEnabled={false}
      />
    );

    expect(screen.getByRole('heading', { name: 'Privacy commitments' })).toBeTruthy();
    const group = screen.getByRole('group', { name: 'Privacy posture' });
    expect(group).toBeTruthy();
    expect(screen.getByText('No telemetry')).toBeTruthy();
    expect(screen.getByText('Local-first, no outbound data')).toBeTruthy();
    expect(screen.getByText('Not used for model training')).toBeTruthy();
    // 安全态徽章使用 success 语义色调（文字+颜色双表义，颜色非唯一信息载体）。
    const badges = group.querySelectorAll('.mk-badge--success');
    expect(badges.length).toBe(3);
  });

  it('开关打开时对应徽章切换为 warning 态与英文说明，如实降级不伪装私密', () => {
    renderBadge(
      <PrivacyBadge telemetryEnabled={true} dataEgressEnabled={true} modelTrainingEnabled={true} />
    );

    expect(screen.getByText('Telemetry on')).toBeTruthy();
    expect(screen.getByText('Data egress enabled')).toBeTruthy();
    expect(screen.getByText('Training use enabled')).toBeTruthy();
    const group = screen.getByRole('group', { name: 'Privacy posture' });
    expect(group.querySelectorAll('.mk-badge--warning').length).toBe(3);
    expect(group.querySelectorAll('.mk-badge--success').length).toBe(0);
  });

  it('混合状态下每个徽章独立反映各自信号', () => {
    renderBadge(
      <PrivacyBadge
        telemetryEnabled={false}
        dataEgressEnabled={true}
        modelTrainingEnabled={false}
      />
    );

    const group = screen.getByRole('group', { name: 'Privacy posture' });
    expect(group.querySelectorAll('.mk-badge--success').length).toBe(2);
    expect(group.querySelectorAll('.mk-badge--warning').length).toBe(1);
    expect(screen.getByText('Data egress enabled')).toBeTruthy();
    expect(screen.getByText('No telemetry')).toBeTruthy();
  });
});
