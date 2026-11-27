// SPDX-License-Identifier: MIT

/**
 * timeline 折叠面板（E4S6 建 / M1S8 接真实发射点）。
 *
 * 主工作区内的过程可视化：默认折叠，展开后按 seq 列出步骤节点（规划/工具/观察/产物），
 * 每个节点可再展开看明细。状态用 Badge 文案+颜色双重表义（不只靠颜色），列表是带
 * aria-live 的 region，新节点到达时读屏会播报。M1S8 起节点由 Rust 侧 TimelineEmitter 在
 * 真实工具调用时经 timeline-event 发射，不再有 mock 演示入口。
 */
import { useState } from 'react';

import { Badge, Button, EmptyState } from '../../components/ui';
import type { BadgeTone } from '../../components/ui';
import { useI18n } from '../../lib/i18n';
import {
  TIMELINE_KIND_KEYS,
  TIMELINE_STATUS_KEYS,
  formatDuration,
  type TimelineNode,
  type TimelineNodeStatus,
} from './types';
import { useTimeline } from './useTimeline';
import './timeline.css';

interface TimelinePanelProps {
  sessionId: string;
}

const STATUS_TONE: Record<TimelineNodeStatus, BadgeTone> = {
  running: 'info',
  done: 'success',
  error: 'danger',
};

function TimelineNodeRow({ node }: { node: TimelineNode }): React.JSX.Element {
  const { t } = useI18n();
  const [expanded, setExpanded] = useState(false);
  const hasDetail = Boolean(node.detail);
  const panelId = `timeline-node-detail-${node.id}`;

  return (
    <li className="mk-timeline__node" data-status={node.status}>
      <div className="mk-timeline__node-head">
        <Badge tone="neutral" className="mk-timeline__kind">
          {t(TIMELINE_KIND_KEYS[node.kind])}
        </Badge>
        <span className="mk-timeline__node-title" title={node.title}>
          {node.title}
        </span>
        <Badge tone={STATUS_TONE[node.status]} dot={node.status === 'running'}>
          {t(TIMELINE_STATUS_KEYS[node.status])}
        </Badge>
        <span className="mk-timeline__duration">{formatDuration(node.durationMs)}</span>
        {hasDetail ? (
          <button
            type="button"
            className="mk-timeline__detail-toggle"
            aria-expanded={expanded}
            aria-controls={panelId}
            onClick={() => setExpanded((value) => !value)}
          >
            {expanded ? t('timeline.collapseDetail') : t('timeline.expandDetail')}
          </button>
        ) : null}
      </div>
      {hasDetail && expanded ? (
        <div id={panelId} className="mk-timeline__detail">
          <span className="mk-timeline__detail-source">
            {t('timeline.source', { source: node.source })}
          </span>
          <p className="mk-timeline__detail-text">{node.detail}</p>
        </div>
      ) : null}
    </li>
  );
}

export function TimelinePanel({ sessionId }: TimelinePanelProps): React.JSX.Element {
  const { t } = useI18n();
  const [collapsed, setCollapsed] = useState(false);
  const { nodes, clear } = useTimeline(sessionId);
  const runningCount = nodes.filter((node) => node.status === 'running').length;

  return (
    <section className="mk-timeline" aria-label={t('timeline.section')}>
      <div className="mk-timeline__header">
        <button
          type="button"
          className="mk-timeline__collapse-toggle"
          aria-expanded={!collapsed}
          aria-controls="merak-timeline-body"
          onClick={() => setCollapsed((value) => !value)}
        >
          <span
            className={`mk-timeline__chevron${collapsed ? ' mk-timeline__chevron--collapsed' : ''}`}
            aria-hidden="true"
          >
            ▾
          </span>
          {t('timeline.section')}
          {nodes.length > 0 ? (
            <span
              className="mk-timeline__count"
              aria-label={t('timeline.stepsCount', { count: nodes.length })}
            >
              {nodes.length}
            </span>
          ) : null}
        </button>
        {!collapsed && nodes.length > 0 ? (
          <div className="mk-timeline__actions">
            <Button size="sm" variant="ghost" onClick={clear}>
              {t('timeline.clear')}
            </Button>
          </div>
        ) : null}
      </div>

      {!collapsed ? (
        <div id="merak-timeline-body" className="mk-timeline__body">
          {nodes.length === 0 ? (
            <EmptyState
              className="mk-timeline__empty"
              title={t('timeline.empty.title')}
              description={t('timeline.empty.desc')}
            />
          ) : (
            <ol
              className="mk-timeline__list"
              role="log"
              aria-live="polite"
              aria-label={t('timeline.nodeList')}
              aria-busy={runningCount > 0}
            >
              {nodes.map((node) => (
                <TimelineNodeRow key={node.id} node={node} />
              ))}
            </ol>
          )}
        </div>
      ) : null}
    </section>
  );
}
