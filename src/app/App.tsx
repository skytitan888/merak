// SPDX-License-Identifier: MIT

// E2S3 一级导航与路由：App 是路由 + 外壳（AppShell）的唯一装配点。
// 生产构建剔除 style-guide：import.meta.env.DEV 保证路由与 chunk 不进 release。
import type { ReactNode } from 'react';

import { ApprovalCenter } from '../features/mcp/ApprovalCenter';
import { BoardPanel } from '../features/board/BoardPanel';
import { McpSettingsView } from '../features/mcp/McpSettingsView';
import { ProviderSettingsView } from '../features/providers/ProviderSettingsView';
import { SecuritySettingsView } from '../features/security/SecuritySettingsView';
import { AppearanceSettingsView } from '../features/appearance/AppearanceSettingsView';
import { PrivacySettingsView } from '../features/privacy/PrivacySettingsView';
import { useChatSlots } from '../features/sessions/useChatSlots';
import { AppShell } from '../features/shell/AppShell';
import { ComingSoon } from '../features/shell/ComingSoon';
import { SettingsPlaceholder } from '../features/shell/SettingsPlaceholder';
import { SettingsShell } from '../features/shell/SettingsShell';
import { StyleGuide } from '../features/shell/StyleGuide';
import '../features/shell/style-guide.css';
import { useRoute, type RouteId, type SettingsSub } from '../features/shell/router';
import { useI18n, type MessageKey } from '../lib/i18n';
import './app.css';

/** 未交付一级入口的名称 i18n 键（与 NavRail labelKey 同源），用于 ComingSoon 标题。 */
const COMING_SOON_LABEL_KEYS: Partial<Record<RouteId, MessageKey>> = {
  agents: 'nav.agents',
  knowledge: 'nav.knowledge',
  market: 'nav.market',
  devices: 'nav.devices',
};

/** 统一外壳：所有生产路由都包在 AppShell 里，导航栏全局常驻；非 chat 路由无中栏。 */
function ShellRoute({
  activeNav,
  sidebar,
  children,
}: {
  activeNav: RouteId;
  sidebar?: ReactNode;
  children: ReactNode;
}): React.JSX.Element {
  return (
    <AppShell activeNav={activeNav} {...(sidebar ? { sidebar } : {})}>
      {children}
    </AppShell>
  );
}

/** 对话路由：仅在 chat 路由挂载，避免设置页触发会话自动创建与 IPC 订阅。 */
function ChatRoute(): React.JSX.Element {
  const slots = useChatSlots();
  return (
    <ShellRoute activeNav="chat" sidebar={slots.sidebar}>
      {slots.workspace}
    </ShellRoute>
  );
}

/** 设置路由：五层骨架固定顺序，providers/mcp/security/privacy 接真实视图，外观静态占位。 */
function SettingsRoute({ sub }: { sub: SettingsSub }): React.JSX.Element {
  return (
    <ShellRoute activeNav="settings">
      <SettingsShell activeSub={sub}>
        {sub === 'providers' ? (
          <ProviderSettingsView />
        ) : sub === 'mcp' ? (
          <McpSettingsView />
        ) : sub === 'security' ? (
          <SecuritySettingsView />
        ) : sub === 'appearance' ? (
          <AppearanceSettingsView />
        ) : sub === 'privacy' ? (
          <PrivacySettingsView />
        ) : (
          <SettingsPlaceholder sub={sub} />
        )}
      </SettingsShell>
    </ShellRoute>
  );
}

export function App(): React.JSX.Element {
  const route = useRoute();
  const { t } = useI18n();

  // dev 专用样式总览：独立全屏，不进 AppShell，release 构建被剔除。
  if (import.meta.env.DEV && route.hash === '#/style-guide') {
    return <StyleGuide />;
  }

  let routeView: React.JSX.Element;
  switch (route.nav) {
    case 'chat':
      routeView = <ChatRoute />;
      break;
    case 'settings':
      routeView = <SettingsRoute sub={route.settingsSub ?? 'providers'} />;
      break;
    case 'board':
      routeView = (
        <ShellRoute activeNav="board">
          <BoardPanel />
        </ShellRoute>
      );
      break;
    default: {
      // 5 个未交付入口：保留可直达 hash，但渲染 ComingSoon 占位（非死链）。
      const labelKey = COMING_SOON_LABEL_KEYS[route.nav];
      const label = labelKey ? t(labelKey) : t('comingSoon.genericModule');
      routeView = (
        <ShellRoute activeNav={route.nav}>
          <ComingSoon label={label} />
        </ShellRoute>
      );
    }
  }

  // 审批中心全局挂载：任何生产路由下出现硬暂停都弹窗（style-guide 提前返回，不挂）。
  return (
    <>
      {routeView}
      <ApprovalCenter />
    </>
  );
}
