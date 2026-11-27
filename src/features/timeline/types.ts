// SPDX-License-Identifier: MIT

import type { MessageKey } from '../../lib/i18n';

/**
 * timeline 步骤节点类型与解析（E4S6）。
 *
 * 后端 `timeline-event` 的 payload 只承载已序列化的 `nodeJson`（见 bindings.ts TimelineEvent），
 * 真实节点类型在 M1 才由 Rust 侧定型。M0 在前端把节点形状固定下来：四类步骤（规划/工具/观察/
 * 产物）× 三态（运行中/完成/失败），附带耗时、来源与可选明细。
 *
 * 解析对脏数据零信任：任何字段缺失或类型不符都返回 null，由订阅侧丢弃而不是抛错打断对话。
 */

/** 步骤节点类别，对应产品信息架构里的四种过程节点。 */
export type TimelineNodeKind = 'plan' | 'tool' | 'observation' | 'artifact';

/** 节点生命周期状态。M0 不引入 cancelled/pending，避免为未发生的流程预埋分支。 */
export type TimelineNodeStatus = 'running' | 'done' | 'error';

export interface TimelineNode {
  /** 节点唯一 id；同一 id 的后续事件视为对该节点的更新（upsert）。 */
  id: string;
  /** 归属会话，与 TimelineEvent.sessionId 双重核对，避免串会话。 */
  sessionId: string;
  kind: TimelineNodeKind;
  status: TimelineNodeStatus;
  /** 一句话人类可读标题（如「调用 filesystem 工具」）。 */
  title: string;
  /** 单调序号，节点按 seq 升序排列；同 seq 再按 startedAt 排。 */
  seq: number;
  /** 开始时间（Unix epoch 毫秒）。 */
  startedAt: number;
  /** 已耗时毫秒；running 节点为当前累计，终态节点为最终耗时，未知给 0。 */
  durationMs: number;
  /** 来源标识：mock 演示给 'mock'，真实事件 M1 填工具名/规划器名等；缺失归一 'unknown'。 */
  source: string;
  /** 可选结构化明细，折叠区展示；M0 mock 放工具入参/观察摘要等。 */
  detail?: string;
}

/** 四类节点的 i18n key（Badge/aria 文案单一数据源；经 useI18n 翻译）。 */
export const TIMELINE_KIND_KEYS: Record<TimelineNodeKind, MessageKey> = {
  plan: 'timeline.kind.plan',
  tool: 'timeline.kind.tool',
  observation: 'timeline.kind.observation',
  artifact: 'timeline.kind.artifact',
};

/** 三态的 i18n key。 */
export const TIMELINE_STATUS_KEYS: Record<TimelineNodeStatus, MessageKey> = {
  running: 'timeline.status.running',
  done: 'timeline.status.done',
  error: 'timeline.status.error',
};

const NODE_KINDS: readonly TimelineNodeKind[] = ['plan', 'tool', 'observation', 'artifact'];
const NODE_STATUSES: readonly TimelineNodeStatus[] = ['running', 'done', 'error'];

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null;
}

function asFiniteNumber(value: unknown): number | null {
  return typeof value === 'number' && Number.isFinite(value) ? value : null;
}

function asKind(value: unknown): TimelineNodeKind | null {
  return typeof value === 'string' && NODE_KINDS.includes(value as TimelineNodeKind)
    ? (value as TimelineNodeKind)
    : null;
}

function asStatus(value: unknown): TimelineNodeStatus | null {
  return typeof value === 'string' && NODE_STATUSES.includes(value as TimelineNodeStatus)
    ? (value as TimelineNodeStatus)
    : null;
}

/**
 * 解析一条 timeline-event 里的 nodeJson。
 *
 * @param nodeJson 后端透传的序列化节点字符串
 * @param expectedSessionId 事件外层 sessionId，用于交叉核对归属
 * @returns 合法节点；JSON 非法、必填缺失或会话不符时返回 null（调用方静默丢弃）
 */
export function parseTimelineNode(
  nodeJson: string,
  expectedSessionId: string
): TimelineNode | null {
  let parsed: unknown;
  try {
    parsed = JSON.parse(nodeJson);
  } catch {
    return null;
  }
  if (!isRecord(parsed)) return null;

  const id = typeof parsed.id === 'string' ? parsed.id : null;
  const sessionId = typeof parsed.sessionId === 'string' ? parsed.sessionId : null;
  const kind = asKind(parsed.kind);
  const status = asStatus(parsed.status);
  const title = typeof parsed.title === 'string' ? parsed.title : null;
  const seq = asFiniteNumber(parsed.seq);
  const startedAt = asFiniteNumber(parsed.startedAt);
  const durationMs = asFiniteNumber(parsed.durationMs);
  const source = typeof parsed.source === 'string' ? parsed.source : null;

  if (!id || !sessionId || !kind || !status || !title || seq === null || startedAt === null) {
    return null;
  }
  if (sessionId !== expectedSessionId) return null;

  const node: TimelineNode = {
    id,
    sessionId,
    kind,
    status,
    title,
    seq,
    startedAt,
    durationMs: durationMs ?? 0,
    source: source ?? 'unknown',
  };
  if (typeof parsed.detail === 'string' && parsed.detail.length > 0) {
    node.detail = parsed.detail;
  }
  return node;
}

/** 节点排序：seq 优先，其次开始时间，最后 id 保证全序稳定。 */
export function compareTimelineNodes(a: TimelineNode, b: TimelineNode): number {
  if (a.seq !== b.seq) return a.seq - b.seq;
  if (a.startedAt !== b.startedAt) return a.startedAt - b.startedAt;
  return a.id.localeCompare(b.id);
}

/** 把一个节点按 id upsert 进有序列表，返回新数组（不就地改入参）。 */
export function upsertTimelineNode(
  nodes: readonly TimelineNode[],
  incoming: TimelineNode
): TimelineNode[] {
  const index = nodes.findIndex((node) => node.id === incoming.id);
  const next =
    index === -1 ? [...nodes, incoming] : nodes.map((node, i) => (i === index ? incoming : node));
  return [...next].sort(compareTimelineNodes);
}

/** 耗时毫秒格式化为可读文案：<1s 给毫秒，否则秒保留一位小数。 */
export function formatDuration(durationMs: number): string {
  if (durationMs < 1000) return `${Math.round(durationMs)} ms`;
  return `${(durationMs / 1000).toFixed(1)} s`;
}
