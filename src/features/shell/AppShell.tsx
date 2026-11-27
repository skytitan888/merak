// SPDX-License-Identifier: MIT

/**
 * 应用外壳 AppShell（E2S2）：窄导航 rail ｜ 可拖拽中栏（会话列表）｜ 主工作区。
 *
 * 三档断点（与 tokens.css --breakpoint-*、AppShell.css @media 同值，见 layout.ts 注释）：
 * - wide   (≥1200)：三栏常驻；rail 可 56↔220 折叠；中栏宽度可拖拽并持久化。
 * - medium (860–1200)：rail 收起为 56px 图标栏；中栏隐藏为抽屉（顶部按钮唤出，遮罩/Esc 关）。
 * - narrow (<860)：仅主工作区常驻；rail 与中栏都进抽屉，同一时刻只开一个。
 *
 * 宽度持久化走 localStorage（usePersistentState，存储不可用降级内存态）；不依赖 Rust/AppConfig，
 * 因此本 Story 纯前端。所有几何取值来自 design token（运行时 getComputedStyle 读取后钳制）。
 */
import { useCallback, useEffect, useState, type ReactNode } from 'react';

import { useI18n } from '../../lib/i18n';
import { NavRail } from './NavRail';
import { PanelDivider } from './PanelDivider';
import { MenuIcon, PanelIcon } from './ShellIcons';
import { STORAGE_KEYS, readShellWidthTokens } from './layout';
import { type NavItemId } from './router';
import { TitleBar } from './TitleBar';
import { usePersistentState } from './usePersistentState';
import { useShellTier } from './useShellTier';
import './AppShell.css';

export interface AppShellProps {
  /** 中栏内容（M0 为会话列表 SessionList）；不传则隐藏中栏与分隔条。 */
  sidebar?: ReactNode;
  /** 主工作区内容（对话/设置等）。 */
  children: ReactNode;
  /** 当前一级导航激活入口，默认 chat。 */
  activeNav?: NavItemId;
}

export function AppShell({
  sidebar,
  children,
  activeNav = 'chat',
}: AppShellProps): React.JSX.Element {
  const { t } = useI18n();
  const [navDrawerOpen, setNavDrawerOpen] = useState(false);
  const [sidebarDrawerOpen, setSidebarDrawerOpen] = useState(false);
  const [dragging, setDragging] = useState(false);

  // 跨入 wide 档时收束抽屉：在 tier 变化的 resize 回调里写状态，非 effect 同步路径。
  const tier = useShellTier((next) => {
    if (next === 'wide') {
      setNavDrawerOpen(false);
      setSidebarDrawerOpen(false);
    }
  });
  const isWide = tier === 'wide';

  // 持久化"是否折叠"（默认折叠为 56px 图标栏，符合 DESIGN「常驻窄导航」）；展开态取反。
  const [navCollapsed, setNavCollapsed] = usePersistentState<boolean>(
    STORAGE_KEYS.navCollapsed,
    true,
    (raw): raw is boolean => typeof raw === 'boolean'
  );
  const railExpanded = isWide ? !navCollapsed : false;

  const [sidebarWidth, setSidebarWidth] = usePersistentState<number>(
    STORAGE_KEYS.sidebarWidth,
    readShellWidthTokens().default,
    (raw): raw is number => typeof raw === 'number' && Number.isFinite(raw) && raw > 0
  );

  // 宽度钳制 token 用 state 持有（渲染期不读 ref）；窗口 resize 时在事件回调里刷新。
  const [widthTokens, setWidthTokens] = useState(readShellWidthTokens);
  const clampedWidth = Math.min(widthTokens.max, Math.max(widthTokens.min, sidebarWidth));

  // 窗口尺寸变化（含跨断点）：在 resize 事件链刷新 token，非 effect 同步路径。
  useEffect(() => {
    const syncTokens = (): void => setWidthTokens(readShellWidthTokens());
    window.addEventListener('resize', syncTokens);
    return () => window.removeEventListener('resize', syncTokens);
  }, []);

  const handleResize = useCallback(
    (next: number): void => {
      setSidebarWidth(Math.min(widthTokens.max, Math.max(widthTokens.min, next)));
    },
    [setSidebarWidth, widthTokens.max, widthTokens.min]
  );

  // 非 wide 档同一时刻只允许一个抽屉；Esc 关闭任意抽屉（Modal 内部也监听 Esc，互不冲突）。
  useEffect(() => {
    if (isWide) return;
    const onKey = (event: KeyboardEvent): void => {
      if (event.key === 'Escape') {
        setNavDrawerOpen(false);
        setSidebarDrawerOpen(false);
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [isWide]);

  const openNavDrawer = (): void => {
    setSidebarDrawerOpen(false);
    setNavDrawerOpen(true);
  };
  const openSidebarDrawer = (): void => {
    setNavDrawerOpen(false);
    setSidebarDrawerOpen(true);
  };
  const closeDrawers = (): void => {
    setNavDrawerOpen(false);
    setSidebarDrawerOpen(false);
  };

  const hasSidebar = sidebar !== undefined;
  const showInlineSidebar = isWide && hasSidebar;
  const anyDrawerOpen = navDrawerOpen || sidebarDrawerOpen;

  return (
    <div className="mk-shell-root">
      <TitleBar />
      <div
        className={[
          'mk-shell',
          `mk-shell--${tier}`,
          dragging ? 'mk-shell--dragging' : '',
          anyDrawerOpen ? 'mk-shell--drawer-open' : '',
        ].join(' ')}
      >
        {/* 跳过导航直达主内容：WCAG 2.4.1，默认视觉隐藏，键盘聚焦时显现。 */}
        <a className="mk-shell__skip-link" href="#merak-main-content">
          {t('shell.skipLink')}
        </a>

        {!isWide ? (
          <div className="mk-shell__toolbar" role="toolbar" aria-label={t('shell.toolbar')}>
            <button
              type="button"
              className="mk-shell__toolbar-btn"
              onClick={openNavDrawer}
              aria-label={t('shell.openNav')}
              aria-expanded={navDrawerOpen}
            >
              <MenuIcon className="mk-shell__toolbar-icon" />
            </button>
            {hasSidebar ? (
              <button
                type="button"
                className="mk-shell__toolbar-btn"
                onClick={openSidebarDrawer}
                aria-label={t('shell.openSidebar')}
                aria-expanded={sidebarDrawerOpen}
              >
                <PanelIcon className="mk-shell__toolbar-icon" />
              </button>
            ) : null}
          </div>
        ) : null}

        {isWide ? (
          <NavRail
            expanded={railExpanded}
            activeId={activeNav}
            onToggleCollapse={() => setNavCollapsed(!navCollapsed)}
          />
        ) : null}

        {showInlineSidebar ? (
          <>
            <aside
              className="mk-shell__sidebar"
              style={{ width: `${clampedWidth}px` }}
              aria-label={t('shell.sidebarRegion')}
            >
              {sidebar}
            </aside>
            <PanelDivider
              width={clampedWidth}
              min={widthTokens.min}
              max={widthTokens.max}
              keyboardStep={widthTokens.default}
              onDragStateChange={setDragging}
              onResize={handleResize}
            />
          </>
        ) : null}

        <main
          id="merak-main-content"
          className="mk-shell__main"
          aria-label={t('shell.mainRegion')}
          tabIndex={-1}
        >
          {children}
        </main>

        {!isWide && navDrawerOpen ? (
          <div className="mk-shell__backdrop" onClick={closeDrawers} aria-hidden="true" />
        ) : null}
        {!isWide && sidebarDrawerOpen && hasSidebar ? (
          <div className="mk-shell__backdrop" onClick={closeDrawers} aria-hidden="true" />
        ) : null}

        {!isWide && navDrawerOpen ? (
          <div
            className="mk-shell__drawer mk-shell__drawer--nav"
            role="dialog"
            aria-modal="true"
            aria-label={t('shell.navDrawer')}
          >
            <div className="mk-shell__drawer-head">
              <span className="mk-shell__drawer-title">{t('shell.navDrawerTitle')}</span>
              <button
                type="button"
                className="mk-shell__toolbar-btn"
                onClick={closeDrawers}
                aria-label={t('shell.closeNav')}
              >
                ×
              </button>
            </div>
            <NavRail expanded activeId={activeNav} />
          </div>
        ) : null}

        {!isWide && sidebarDrawerOpen && hasSidebar ? (
          <div
            className="mk-shell__drawer mk-shell__drawer--sidebar"
            role="dialog"
            aria-modal="true"
            aria-label={t('shell.sidebarDrawer')}
          >
            <div className="mk-shell__drawer-head">
              <span className="mk-shell__drawer-title">{t('shell.sidebarDrawerTitle')}</span>
              <button
                type="button"
                className="mk-shell__toolbar-btn"
                onClick={closeDrawers}
                aria-label={t('shell.closeSidebar')}
              >
                ×
              </button>
            </div>
            <div className="mk-shell__drawer-body">{sidebar}</div>
          </div>
        ) : null}
      </div>
    </div>
  );
}
