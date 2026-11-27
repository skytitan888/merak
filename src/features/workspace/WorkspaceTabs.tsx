// SPDX-License-Identifier: MIT

/**
 * 主工作区标签容器（M1S10）。
 *
 * 对齐 DESIGN.md:37 的「主工作区（标签切换 timeline / 屏幕直播 / diff / 产物）」：
 * 把 E4S6 内嵌折叠的 TimelinePanel 收编为 timeline 标签，屏幕直播/diff/产物先做占位
 * （对应能力在后续 Story 填充：diff=M1S12，屏幕直播/产物见 F12 等）。
 *
 * 无障碍（E2S6 基线）：WAI-ARIA Tabs 模式——tablist 容器带 aria-label，每个 tab 带
 * role=tab/aria-selected/aria-controls，面板 role=tabpanel/aria-labelledby；roving
 * tabindex（仅活跃 tab 在 Tab 序，其余 -1），方向键左右/Home/End 切换，符合 WCAG 2.1。
 * 非活跃标签内容不挂载（条件渲染），避免占位/重型面板占渲染与副作用。
 */
import { useCallback, useId, useRef, useState } from 'react';

import { EmptyState } from '../../components/ui';
import { useI18n, type MessageKey } from '../../lib/i18n';
import './workspace-tabs.css';

export type WorkspaceTabId = 'timeline' | 'screen' | 'diff' | 'artifact';

interface TabDefinition {
  id: WorkspaceTabId;
  labelKey: MessageKey;
  placeholder?: { titleKey: MessageKey; descriptionKey: MessageKey };
}

/** 标签顺序即产品 IA 顺序（DESIGN:37），单一数据源，键盘导航与渲染都遍历它。 */
const TAB_DEFINITIONS: readonly TabDefinition[] = [
  { id: 'timeline', labelKey: 'workspace.tab.timeline' },
  {
    id: 'screen',
    labelKey: 'workspace.tab.screen',
    placeholder: {
      titleKey: 'workspace.screen.title',
      descriptionKey: 'workspace.screen.desc',
    },
  },
  {
    id: 'diff',
    labelKey: 'workspace.tab.diff',
    // M1S12 起由 CheckpointDiffView 承载真实内容；无占位，未传 diff 时回退空态。
  },
  {
    id: 'artifact',
    labelKey: 'workspace.tab.artifact',
    placeholder: {
      titleKey: 'workspace.artifact.title',
      descriptionKey: 'workspace.artifact.desc',
    },
  },
] as const;

export interface WorkspaceTabsProps {
  /** 时间线标签的真实内容；仅在该标签活跃时挂载。 */
  timeline: React.ReactNode;
  /** Diff 标签的真实内容（M1S12 检查点同屏视图）；仅在该标签活跃时挂载。 */
  diff?: React.ReactNode;
  /** 初始激活标签，默认时间线。 */
  defaultActive?: WorkspaceTabId;
}

export function WorkspaceTabs({
  timeline,
  diff,
  defaultActive = 'timeline',
}: WorkspaceTabsProps): React.JSX.Element {
  const { t } = useI18n();
  const [active, setActive] = useState<WorkspaceTabId>(defaultActive);
  const baseId = useId();
  const tabRefs = useRef<Record<WorkspaceTabId, HTMLButtonElement | null>>({
    timeline: null,
    screen: null,
    diff: null,
    artifact: null,
  });

  const focusTab = useCallback((id: WorkspaceTabId): void => {
    setActive(id);
    tabRefs.current[id]?.focus();
  }, []);

  // roving tabindex + 方向键：Left/Right 循环，Home/End 跳首尾。
  const handleKeyDown = useCallback(
    (event: React.KeyboardEvent<HTMLButtonElement>, id: WorkspaceTabId): void => {
      const index = TAB_DEFINITIONS.findIndex((tab) => tab.id === id);
      const last = TAB_DEFINITIONS.length - 1;
      let next: number | null = null;
      switch (event.key) {
        case 'ArrowRight':
          next = index === last ? 0 : index + 1;
          break;
        case 'ArrowLeft':
          next = index === 0 ? last : index - 1;
          break;
        case 'Home':
          next = 0;
          break;
        case 'End':
          next = last;
          break;
        default:
          return;
      }
      event.preventDefault();
      const target = TAB_DEFINITIONS[next];
      if (target) focusTab(target.id);
    },
    [focusTab]
  );

  const activeDefinition = TAB_DEFINITIONS.find((tab) => tab.id === active) ?? TAB_DEFINITIONS[0]!;

  return (
    <div className="mk-workspace-tabs">
      <div
        className="mk-workspace-tabs__tablist"
        role="tablist"
        aria-label={t('workspace.tablist')}
      >
        {TAB_DEFINITIONS.map((tab) => {
          const selected = tab.id === active;
          const tabId = `${baseId}-tab-${tab.id}`;
          const panelId = `${baseId}-panel-${tab.id}`;
          return (
            <button
              key={tab.id}
              ref={(el) => {
                tabRefs.current[tab.id] = el;
              }}
              type="button"
              role="tab"
              id={tabId}
              aria-selected={selected}
              aria-controls={panelId}
              tabIndex={selected ? 0 : -1}
              className={`mk-workspace-tabs__tab${selected ? ' mk-workspace-tabs__tab--active' : ''}`}
              onClick={() => setActive(tab.id)}
              onKeyDown={(event) => handleKeyDown(event, tab.id)}
            >
              {t(tab.labelKey)}
            </button>
          );
        })}
      </div>

      <div
        role="tabpanel"
        id={`${baseId}-panel-${activeDefinition.id}`}
        aria-labelledby={`${baseId}-tab-${activeDefinition.id}`}
        className="mk-workspace-tabs__panel"
        tabIndex={0}
      >
        {/* 非活跃标签不挂载：时间线/diff 的副作用（IPC 订阅/列表拉取）只在其可见时运行。 */}
        {active === 'timeline' ? (
          timeline
        ) : active === 'diff' ? (
          (diff ?? (
            <EmptyState
              className="mk-workspace-tabs__placeholder"
              title={t('workspace.diff.title')}
              description={t('workspace.diff.empty')}
            />
          ))
        ) : (
          <EmptyState
            className="mk-workspace-tabs__placeholder"
            title={
              activeDefinition.placeholder
                ? t(activeDefinition.placeholder.titleKey)
                : t(activeDefinition.labelKey)
            }
            {...(activeDefinition.placeholder
              ? { description: t(activeDefinition.placeholder.descriptionKey) }
              : {})}
          />
        )}
      </div>
    </div>
  );
}
