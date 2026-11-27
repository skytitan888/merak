// SPDX-License-Identifier: MIT

/**
 * 设置中心未交付分区的静态占位（E2S4）。
 *
 * 权限与安全 / 外观 / 数据与隐私三层在 M0 只建骨架；复用 EmptyState 保持五态视觉一致，
 * 纯展示、无 IPC 依赖，明确告知规划状态而非空白页。M1S6 起文案走 i18n。
 */
import { EmptyState } from '../../components/ui';
import { useI18n } from '../../lib/i18n';
import { settingsSectionDescriptionKey, settingsSectionLabelKey } from './SettingsShell';
import type { SettingsSub } from './router';

export interface SettingsPlaceholderProps {
  sub: Exclude<SettingsSub, 'providers' | 'mcp'>;
}

export function SettingsPlaceholder({ sub }: SettingsPlaceholderProps): React.JSX.Element {
  const { t } = useI18n();
  const label = t(settingsSectionLabelKey(sub));
  return (
    <div
      className="mk-settings-placeholder"
      aria-label={t('settings.placeholder.ariaLabel', { label })}
    >
      <EmptyState
        className="mk-settings-placeholder__state"
        title={t('comingSoon.title', { label })}
        description={t(settingsSectionDescriptionKey(sub))}
      />
    </div>
  );
}
