// SPDX-License-Identifier: MIT

/**
 * 看板 run 状态展示映射纯函数（M2S10）。
 *
 * 线值（BoardRunStatus，snake_case）来自 Rust DTO 单一来源，不参与翻译；这里只把它
 * 映射到设计系统的 Badge tone 与 i18n 文案键。颜色不单独承载信息——Badge 同时渲染
 * 本地化文案，满足「颜色+文本」双通道可访问性。
 */
import type { BadgeTone } from '../../components/ui';
import type { BoardRunStatus } from '../../lib/ipc';
import type { MessageKey } from '../../lib/i18n';

const STATUS_BADGE_TONE: Record<BoardRunStatus, BadgeTone> = {
  queued: 'neutral',
  running: 'info',
  succeeded: 'success',
  failed: 'danger',
  cancelled: 'warning',
};

const STATUS_LABEL_KEY: Record<BoardRunStatus, MessageKey> = {
  queued: 'board.status.queued',
  running: 'board.status.running',
  succeeded: 'board.status.succeeded',
  failed: 'board.status.failed',
  cancelled: 'board.status.cancelled',
};

export function runStatusTone(status: BoardRunStatus): BadgeTone {
  return STATUS_BADGE_TONE[status];
}

export function runStatusLabelKey(status: BoardRunStatus): MessageKey {
  return STATUS_LABEL_KEY[status];
}

/** 聚合计数的展示顺序与文案键（单一来源，摘要条与可访问统计共用）。 */
export const COUNT_FIELDS = [
  { field: 'queued', labelKey: 'board.counts.queued' },
  { field: 'running', labelKey: 'board.counts.running' },
  { field: 'waitingApproval', labelKey: 'board.counts.waitingApproval' },
  { field: 'succeeded', labelKey: 'board.counts.succeeded' },
  { field: 'failed', labelKey: 'board.counts.failed' },
  { field: 'cancelled', labelKey: 'board.counts.cancelled' },
] as const;

export type CountField = (typeof COUNT_FIELDS)[number]['field'];
