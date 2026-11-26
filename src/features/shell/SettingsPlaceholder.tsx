// SPDX-License-Identifier: MIT

/**
 * 设置中心未交付分区的静态占位（E2S4）。
 *
 * 权限与安全 / 外观 / 数据与隐私三层在 M0 只建骨架；复用 EmptyState 保持五态视觉一致，
 * 纯展示、无 IPC 依赖，明确告知规划状态而非空白页。
 */
import { EmptyState } from '../../components/ui';
import { settingsSectionDescription, settingsSectionLabel } from './SettingsShell';
import type { SettingsSub } from './router';

export interface SettingsPlaceholderProps {
  sub: Exclude<SettingsSub, 'providers' | 'mcp'>;
}

export function SettingsPlaceholder({ sub }: SettingsPlaceholderProps): React.JSX.Element {
  return (
    <div className="mk-settings-placeholder" aria-label={`${settingsSectionLabel(sub)}（规划中）`}>
      <EmptyState
        className="mk-settings-placeholder__state"
        title={`${settingsSectionLabel(sub)} · Coming soon`}
        description={settingsSectionDescription(sub)}
      />
    </div>
  );
}
