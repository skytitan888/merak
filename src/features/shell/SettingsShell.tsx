// SPDX-License-Identifier: MIT

/**
 * 设置中心五层骨架（E2S4）。
 *
 * 分区顺序由 router.ts 的 SETTINGS_SECTION_ORDER 单一数据源驱动，DESIGN.md:38 要求固定不可换：
 * 模型提供商 → MCP/工具 → 权限与安全 → 外观 → 数据与隐私。前两层接入真实视图，后三层在 M0
 * 仅渲染静态占位。导航走原生锚点 + hashchange，保持与一级 NavRail 相同的键盘可达性。
 */
import type { ReactNode } from 'react';

import { HASH_BY_SETTINGS_SUB, SETTINGS_SECTION_ORDER, type SettingsSub } from './router';
import './SettingsShell.css';

const SECTION_LABELS: Record<SettingsSub, string> = {
  providers: '模型提供商',
  mcp: 'MCP / 工具',
  security: '权限与安全',
  appearance: '外观',
  privacy: '数据与隐私',
};

const SECTION_DESCRIPTIONS: Record<SettingsSub, string> = {
  providers: '接入与诊断模型 provider，API key 仅写入系统保险库。',
  mcp: '管理本地 Model Context Protocol server 与工具调用。',
  security: '工具审批、权限策略与安全边界将在后续里程碑落地。',
  appearance: '主题、密度与界面偏好将在后续里程碑落地。',
  privacy: '本地数据、遥测与导出/清除策略将在后续里程碑落地。',
};

export function settingsSectionLabel(sub: SettingsSub): string {
  return SECTION_LABELS[sub];
}

export function settingsSectionDescription(sub: SettingsSub): string {
  return SECTION_DESCRIPTIONS[sub];
}

export interface SettingsShellProps {
  /** 当前激活的设置分区，用于 aria-current 与视觉高亮。 */
  activeSub: SettingsSub;
  /** 分区主内容：真实视图或静态占位。 */
  children: ReactNode;
}

export function SettingsShell({ activeSub, children }: SettingsShellProps): React.JSX.Element {
  return (
    <div className="mk-settings-shell">
      <nav className="mk-settings-shell__nav" aria-label="设置分区">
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
                  {SECTION_LABELS[sub]}
                </a>
              </li>
            );
          })}
        </ul>
      </nav>
      <section className="mk-settings-shell__content" aria-label={SECTION_LABELS[activeSub]}>
        {children}
      </section>
    </div>
  );
}
