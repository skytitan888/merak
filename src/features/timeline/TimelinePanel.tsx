/**
 * timeline 折叠面板（E4S6）。
 *
 * 主工作区内的过程可视化：默认折叠，展开后按 seq 列出步骤节点（规划/工具/观察/产物），
 * 每个节点可再展开看明细。状态用 Badge 文案+颜色双重表义（不只靠颜色），列表是带
 * aria-live 的 region，新节点到达时读屏会播报。M0 用内置 mock 驱动，真实事件 M1 接。
 */
import { useState } from 'react';

import { Badge, Button, EmptyState } from '../../components/ui';
import type { BadgeTone } from '../../components/ui';
import {
  TIMELINE_KIND_LABELS,
  TIMELINE_STATUS_LABELS,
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
  const [expanded, setExpanded] = useState(false);
  const hasDetail = Boolean(node.detail);
  const panelId = `timeline-node-detail-${node.id}`;

  return (
    <li className="mk-timeline__node" data-status={node.status}>
      <div className="mk-timeline__node-head">
        <Badge tone="neutral" className="mk-timeline__kind">
          {TIMELINE_KIND_LABELS[node.kind]}
        </Badge>
        <span className="mk-timeline__node-title" title={node.title}>
          {node.title}
        </span>
        <Badge tone={STATUS_TONE[node.status]} dot={node.status === 'running'}>
          {TIMELINE_STATUS_LABELS[node.status]}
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
            {expanded ? '收起' : '明细'}
          </button>
        ) : null}
      </div>
      {hasDetail && expanded ? (
        <div id={panelId} className="mk-timeline__detail">
          <span className="mk-timeline__detail-source">来源：{node.source}</span>
          <p className="mk-timeline__detail-text">{node.detail}</p>
        </div>
      ) : null}
    </li>
  );
}

export function TimelinePanel({ sessionId }: TimelinePanelProps): React.JSX.Element {
  const [collapsed, setCollapsed] = useState(false);
  const { nodes, mockRunning, runMock, clear } = useTimeline(sessionId);
  const runningCount = nodes.filter((node) => node.status === 'running').length;

  return (
    <section className="mk-timeline" aria-label="任务步骤时间线">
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
          任务时间线
          {nodes.length > 0 ? (
            <span className="mk-timeline__count" aria-label={`共 ${nodes.length} 个步骤`}>
              {nodes.length}
            </span>
          ) : null}
        </button>
        {!collapsed ? (
          <div className="mk-timeline__actions">
            <Button
              size="sm"
              variant="secondary"
              loading={mockRunning}
              loadingLabel="演示中…"
              onClick={runMock}
            >
              播放 mock 步骤
            </Button>
            {nodes.length > 0 ? (
              <Button size="sm" variant="ghost" onClick={clear}>
                清空
              </Button>
            ) : null}
          </div>
        ) : null}
      </div>

      {!collapsed ? (
        <div id="merak-timeline-body" className="mk-timeline__body">
          {nodes.length === 0 ? (
            <EmptyState
              className="mk-timeline__empty"
              title="暂无步骤"
              description="M0 阶段后端尚无真实 timeline 发射点，可播放 mock 验证节点结构与折叠交互；真实事件将在 M1 接入。"
              action={
                <Button
                  size="sm"
                  variant="secondary"
                  loading={mockRunning}
                  loadingLabel="演示中…"
                  onClick={runMock}
                >
                  播放 mock 步骤
                </Button>
              }
            />
          ) : (
            <ol
              className="mk-timeline__list"
              role="log"
              aria-live="polite"
              aria-label="步骤节点列表"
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
