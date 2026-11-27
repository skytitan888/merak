// SPDX-License-Identifier: MIT

/**
 * 左侧窄导航栏（E2S2 结构 / E2S3 接正式路由）。DESIGN.md IA 的 7 入口：
 * 会话/智能体/看板/知识库/市场/设备配对/设置。
 *
 * M0 接线范围：
 * - 会话：指向 #/（chat 路由，AppShell 主视图）。
 * - 设置：指向 #/providers（五层设置的第一层；五层分区导航由 SettingsShell 承载，见 E2S4）。
 * - 其余 5 个入口：disabled + Coming soon tooltip（DESIGN 交互态：disabled 须给原因），不可点死链。
 *
 * 可点击入口的 href 集中在 router.ts 的路由表，这里按 NavItemId 映射，避免双处维护。
 * 展开态在宽屏由折叠按钮切换（56↔220 token）；中/窄屏按容器尺寸决定，窄屏不显示文字。
 */
import type { ComponentType, SVGProps } from 'react';

import { Tooltip } from '../../components/ui';
import { useI18n, type MessageKey } from '../../lib/i18n';
import {
  AgentIcon,
  BoardIcon,
  ChatIcon,
  ChevronIcon,
  DeviceIcon,
  KnowledgeIcon,
  MarketIcon,
  SettingsIcon,
} from './ShellIcons';
import { HASH_BY_NAV, type NavItemId } from './router';

interface NavItem {
  id: NavItemId;
  labelKey: MessageKey;
  icon: ComponentType<SVGProps<SVGSVGElement>>;
  /** 可点击入口的路由 hash；缺省表示 M0 未交付（disabled）。 */
  href?: string;
  disabledReason?: string;
}

const NAV_ITEMS: NavItem[] = [
  { id: 'chat', labelKey: 'nav.chat', icon: ChatIcon, href: HASH_BY_NAV.chat },
  { id: 'agents', labelKey: 'nav.agents', icon: AgentIcon, disabledReason: 'Coming soon' },
  { id: 'board', labelKey: 'nav.board', icon: BoardIcon, disabledReason: 'Coming soon' },
  {
    id: 'knowledge',
    labelKey: 'nav.knowledge',
    icon: KnowledgeIcon,
    disabledReason: 'Coming soon',
  },
  { id: 'market', labelKey: 'nav.market', icon: MarketIcon, disabledReason: 'Coming soon' },
  { id: 'devices', labelKey: 'nav.devices', icon: DeviceIcon, disabledReason: 'Coming soon' },
  { id: 'settings', labelKey: 'nav.settings', icon: SettingsIcon, href: HASH_BY_NAV.settings },
];

export interface NavRailProps {
  /** 展开（220px，显示文字）或收起（56px，仅图标）。窄屏抽屉内强制按此值，中屏恒为收起。 */
  expanded: boolean;
  /** 当前激活入口（M0 主视图为 chat）。 */
  activeId: NavItemId;
  /** 宽屏折叠/展开切换；非宽屏不渲染该按钮（抽屉态无此操作）。 */
  onToggleCollapse?: () => void;
}

export function NavRail({ expanded, activeId, onToggleCollapse }: NavRailProps): React.JSX.Element {
  const { t } = useI18n();
  return (
    <nav className="mk-shell__rail" aria-label={t('nav.primary')}>
      <ul className="mk-shell__rail-list">
        {NAV_ITEMS.map((item) => {
          const Icon = item.icon;
          const label = t(item.labelKey);
          const className = [
            'mk-shell__rail-item',
            item.id === activeId ? 'mk-shell__rail-item--active' : '',
          ].join(' ');

          const inner = (
            <>
              <Icon className="mk-shell__rail-icon" />
              {expanded ? <span className="mk-shell__rail-label">{label}</span> : null}
            </>
          );

          if (item.disabledReason) {
            return (
              <li key={item.id} className="mk-shell__rail-li">
                <Tooltip content={item.disabledReason}>
                  <span className="mk-shell__rail-tooltip-host">
                    <button
                      type="button"
                      className={className}
                      disabled
                      aria-disabled="true"
                      // 收起态仅图标无文本节点，显式可访问名避免 focusable-no-name。
                      aria-label={label}
                    >
                      {inner}
                    </button>
                  </span>
                </Tooltip>
              </li>
            );
          }

          return (
            <li key={item.id} className="mk-shell__rail-li">
              <a
                className={className}
                href={item.href}
                aria-current={item.id === activeId ? 'page' : undefined}
                // 收起态仅图标无文本节点，显式可访问名（与展开态可见文本一致）。
                aria-label={label}
              >
                {inner}
              </a>
            </li>
          );
        })}
      </ul>
      {onToggleCollapse ? (
        <button
          type="button"
          className="mk-shell__rail-collapse"
          onClick={onToggleCollapse}
          aria-label={expanded ? t('nav.collapse') : t('nav.expand')}
          title={expanded ? t('nav.collapse') : t('nav.expand')}
        >
          <ChevronIcon className="mk-shell__rail-icon" flipped={expanded} />
          {expanded ? <span className="mk-shell__rail-label">{t('nav.collapseShort')}</span> : null}
        </button>
      ) : null}
    </nav>
  );
}
