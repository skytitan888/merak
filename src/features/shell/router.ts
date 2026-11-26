// SPDX-License-Identifier: MIT

/**
 * 一级导航路由（E2S3）。
 *
 * 真相源是 `location.hash`：天然支持浏览器/ WebView 的前进后退、可收藏、刷新不丢。
 * 另把当前路由冗余写一份到 localStorage，用于**冷启动恢复**——应用以无 hash 方式重开时，
 * 从存储回到上次位置；存储不可用或值非法时安全回退到会话页。
 *
 * 路由表与 NavRail 的 7 个 IA 入口一一对应（见 NavRail.tsx 的 NAV_ITEMS）。M0 仅 chat 与两个
 * 设置子页可进入，其余入口渲染 ComingSoon 占位；未知 hash 一律归一到 chat，不产生死链。
 */
import { useEffect, useState } from 'react';

/** 一级入口 id（与 NavRail 的 NavItemId 同源；NavRail 以此为别名导入）。 */
export type RouteId = 'chat' | 'agents' | 'board' | 'knowledge' | 'market' | 'devices' | 'settings';

/** NavRail 期望的导出名；与 RouteId 同一类型，避免导航与路由各定义一份。 */
export type NavItemId = RouteId;

/**
 * 设置域的五个子路由（同属 settings 一级入口，E2S4 五层骨架）。
 * 顺序固定不可换：providers → mcp → security → appearance → privacy。
 */
export type SettingsSub = 'providers' | 'mcp' | 'security' | 'appearance' | 'privacy';

export interface Route {
  /** 一级入口 id，用于 NavRail 高亮（aria-current）。 */
  nav: RouteId;
  /** 设置子页；仅 nav === 'settings' 时有意义。 */
  settingsSub?: SettingsSub;
  /** 规范化后的 hash（如 '#/'、'#/mcp'）。 */
  hash: string;
}

const ROUTE_STORAGE_KEY = 'merak.route.last';

/** hash → 路由表；未列出的 hash 归一到 chat。 */
const HASH_ROUTES: Record<string, Route> = {
  '#/': { nav: 'chat', hash: '#/' },
  '#/providers': { nav: 'settings', settingsSub: 'providers', hash: '#/providers' },
  '#/mcp': { nav: 'settings', settingsSub: 'mcp', hash: '#/mcp' },
  '#/settings/security': { nav: 'settings', settingsSub: 'security', hash: '#/settings/security' },
  '#/settings/appearance': {
    nav: 'settings',
    settingsSub: 'appearance',
    hash: '#/settings/appearance',
  },
  '#/settings/privacy': { nav: 'settings', settingsSub: 'privacy', hash: '#/settings/privacy' },
  '#/agents': { nav: 'agents', hash: '#/agents' },
  '#/board': { nav: 'board', hash: '#/board' },
  '#/knowledge': { nav: 'knowledge', hash: '#/knowledge' },
  '#/market': { nav: 'market', hash: '#/market' },
  '#/devices': { nav: 'devices', hash: '#/devices' },
  '#/settings': { nav: 'settings', settingsSub: 'providers', hash: '#/settings' },
};

/** 每个一级入口的规范 hash（NavRail 可点击入口据此生成 href；settings 落默认子页 providers）。 */
export const HASH_BY_NAV: Record<RouteId, string> = {
  chat: '#/',
  agents: '#/agents',
  board: '#/board',
  knowledge: '#/knowledge',
  market: '#/market',
  devices: '#/devices',
  settings: '#/providers',
};

/** 设置五层固定顺序（DESIGN.md:38，顺序不可换），SettingsShell 据此渲染分区导航。 */
export const SETTINGS_SECTION_ORDER = [
  'providers',
  'mcp',
  'security',
  'appearance',
  'privacy',
] as const satisfies readonly SettingsSub[];

/** 每个设置子页的规范 hash，与 HASH_ROUTES 的 key 同源。 */
export const HASH_BY_SETTINGS_SUB: Record<SettingsSub, string> = {
  providers: '#/providers',
  mcp: '#/mcp',
  security: '#/settings/security',
  appearance: '#/settings/appearance',
  privacy: '#/settings/privacy',
};

const CHAT_ROUTE: Route = HASH_ROUTES['#/']!;

const ROUTE_IDS = [
  'chat',
  'agents',
  'board',
  'knowledge',
  'market',
  'devices',
  'settings',
] as const;

function isRouteId(value: unknown): value is RouteId {
  return typeof value === 'string' && (ROUTE_IDS as readonly string[]).includes(value);
}

/** 把任意 hash 规范化为已知路由；未识别 hash（如 dev #/style-guide）归一 nav 但保留原始 hash。 */
export function routeFromHash(hash: string): Route {
  return HASH_ROUTES[hash] ?? { ...CHAT_ROUTE, hash };
}

/** 冷启动初始路由：优先当前 hash，其次 localStorage 里的上次入口，最后会话页。 */
function initialRoute(): Route {
  const current = window.location.hash;
  // 有 hash（含未识别的 dev #/style-guide）：归一 nav 归属但保留原始 hash，不强制改写。
  if (current) {
    return routeFromHash(current);
  }
  try {
    const saved = window.localStorage.getItem(ROUTE_STORAGE_KEY);
    if (saved) {
      const parsed: unknown = JSON.parse(saved);
      if (isRouteId(parsed)) {
        // 一级入口恢复：settings 落到其默认子页（providers），其余入口找对应 hash。
        const match = Object.values(HASH_ROUTES).find((r) => r.nav === parsed);
        if (match) return match;
      }
    }
  } catch {
    // 存储不可用/损坏：静默回退。
  }
  return CHAT_ROUTE;
}

function persistRoute(route: Route): void {
  try {
    window.localStorage.setItem(ROUTE_STORAGE_KEY, JSON.stringify(route.nav));
  } catch {
    // 存储不可用：hash 仍是真相源，仅失去冷启动恢复，不报错。
  }
}

/**
 * 订阅当前路由。挂载时若处于无 hash 的冷启动且存在可恢复路由，替换为上次位置（replace 不污染历史）。
 * 返回当前路由；导航本身仍走普通 `<a href="#/...">`，由 hashchange 驱动，无需命令式 API。
 */
export function useRoute(): Route {
  const [route, setRoute] = useState<Route>(initialRoute);

  useEffect(() => {
    // 冷启动恢复：当前无有效 hash 但恢复出非 chat 路由时，replace 到该 hash。
    if (!window.location.hash && route.hash !== CHAT_ROUTE.hash) {
      window.history.replaceState(null, '', route.hash);
    }
    persistRoute(route);

    const onChange = (): void => {
      const next = routeFromHash(window.location.hash);
      setRoute(next);
      persistRoute(next);
    };
    window.addEventListener('hashchange', onChange);
    return () => window.removeEventListener('hashchange', onChange);
    // 仅挂载时做一次冷启动恢复；后续由 hashchange 驱动。
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  return route;
}
