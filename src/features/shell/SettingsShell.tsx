// SPDX-License-Identifier: MIT

/**
 * 设置中心五层骨架（E2S4）。
 *
 * 分区顺序由 router.ts 的 SETTINGS_SECTION_ORDER 单一数据源驱动，DESIGN.md:38 要求固定不可换：
 * 模型提供商 → MCP/工具 → 权限与安全 → 外观 → 数据与隐私。前两层接入真实视图，后三层在 M0
 * 仅渲染静态占位。导航走原生锚点 + hashchange，保持与一级 NavRail 相同的键盘可达性。
 *
 * M1S6：可见文案全部走 i18n，本组件只持有「分区 → 文案键」映射，技术标识符不翻译。
 */
import type { ReactNode } from 'react';

import { useI18n, type MessageKey } from '../../lib/i18n';
import { HASH_BY_SETTINGS_SUB, SETTINGS_SECTION_ORDER, type SettingsSub } from './router';
import './SettingsShell.css';

const SECTION_LABEL_KEYS: Record<SettingsSub, MessageKey> = {
  providers: 'settings.providers',
  mcp: 'settings.mcp',
  security: 'settings.security',
  appearance: 'settings.appearance',
  privacy: 'settings.privacy',
};

const SECTION_DESCRIPTION_KEYS: Record<SettingsSub, MessageKey> = {
  providers: 'settings.providers.desc',
  mcp: 'settings.mcp.desc',
  security: 'settings.security.desc',
  appearance: 'settings.appearance.desc',
  privacy: 'settings.privacy.desc',
};

export function settingsSectionLabelKey(sub: SettingsSub): MessageKey {
  return SECTION_LABEL_KEYS[sub];
}

export function settingsSectionDescriptionKey(sub: SettingsSub): MessageKey {
  return SECTION_DESCRIPTION_KEYS[sub];
}

export interface SettingsShellProps {
  /** 当前激活的设置分区，用于 aria-current 与视觉高亮。 */
  activeSub: SettingsSub;
  /** 分区主内容：真实视图或静态占位。 */
  children: ReactNode;
}

export function SettingsShell({ activeSub, children }: SettingsShellProps): React.JSX.Element {
  const { t } = useI18n();
  const activeLabel = t(SECTION_LABEL_KEYS[activeSub]);
  return (
    <div className="mk-settings-shell">
      <nav className="mk-settings-shell__nav" aria-label={t('settings.sectionNav')}>
        <ul className="mk-settings-shell__nav-list">
          {SETTINGS_SECTION_ORDER.map((sub) => {
            const active = sub === activeSub;
            return (
              <li key={sub} className="mk-settings-shell__nav-item">
                <a
                  className={[
                    'mk-settings-shell__nav-link',
                    active ? 'mk-settings-shell__nav-link--active' : '',
                  ].join(' ')}
                  href={HASH_BY_SETTINGS_SUB[sub]}
                  aria-current={active ? 'page' : undefined}
                >
                  {t(SECTION_LABEL_KEYS[sub])}
                </a>
              </li>
            );
          })}
        </ul>
      </nav>
      <section className="mk-settings-shell__content" aria-label={activeLabel}>
        {children}
      </section>
    </div>
  );
}
