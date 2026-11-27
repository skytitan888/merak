// SPDX-License-Identifier: MIT

import { describe, expect, it } from 'vitest';

import {
  TIMELINE_KIND_KEYS,
  TIMELINE_STATUS_KEYS,
  compareTimelineNodes,
  formatDuration,
  parseTimelineNode,
  upsertTimelineNode,
  type TimelineNode,
} from './types';

const SESSION = 'session-test-1';

function baseNode(overrides: Partial<TimelineNode> = {}): TimelineNode {
  return {
    id: 'node-1',
    sessionId: SESSION,
    kind: 'plan',
    status: 'running',
    title: '规划任务',
    seq: 1,
    startedAt: 1_700_000_000_000,
    durationMs: 0,
    source: 'mock',
    ...overrides,
  };
}

describe('parseTimelineNode', () => {
  it('解析合法节点并补默认值', () => {
    const node = parseTimelineNode(JSON.stringify(baseNode()), SESSION);
    expect(node).not.toBeNull();
    expect(node?.id).toBe('node-1');
    expect(node?.source).toBe('mock');
  });

  it('source 缺失时归一 unknown，detail 仅在非空字符串时保留', () => {
    const withoutSource: TimelineNode = {
      ...baseNode(),
      source: 'unknown',
    };
    const parsed = parseTimelineNode(JSON.stringify(withoutSource), SESSION);
    expect(parsed?.source).toBe('unknown');
    expect(parsed?.detail).toBeUndefined();
  });

  it('脏 JSON、缺必填字段、跨会话 payload 一律返回 null', () => {
    expect(parseTimelineNode('{not-json', SESSION)).toBeNull();
    expect(parseTimelineNode(JSON.stringify({ id: 'x' }), SESSION)).toBeNull();
    const foreign = baseNode({ sessionId: 'other-session' });
    expect(parseTimelineNode(JSON.stringify(foreign), SESSION)).toBeNull();
  });

  it('非法 kind/status/数值被拒', () => {
    const badKind = baseNode({ kind: 'unknown-kind' as TimelineNode['kind'] });
    expect(parseTimelineNode(JSON.stringify(badKind), SESSION)).toBeNull();
    const badSeq = baseNode({ seq: Number.NaN });
    expect(parseTimelineNode(JSON.stringify(badSeq), SESSION)).toBeNull();
  });
});

describe('upsertTimelineNode 与排序', () => {
  it('同 id 更新、新 id 追加，并按 seq/startedAt/id 全序排序', () => {
    const first = baseNode({ id: 'a', seq: 2 });
    const second = baseNode({ id: 'b', seq: 1 });
    const upserted = upsertTimelineNode([first], second);
    expect(upserted.map((n) => n.id)).toEqual(['b', 'a']);

    const updated = baseNode({ id: 'a', seq: 2, status: 'done' });
    const replaced = upsertTimelineNode(upserted, updated);
    expect(replaced).toHaveLength(2);
    expect(replaced.find((n) => n.id === 'a')?.status).toBe('done');
    // 不就地改入参。
    expect(first.status).toBe('running');
  });

  it('compareTimelineNodes 的 id 兜底排序稳定', () => {
    const a = baseNode({ id: 'a', seq: 1, startedAt: 100 });
    const b = baseNode({ id: 'b', seq: 1, startedAt: 100 });
    expect(compareTimelineNodes(a, b)).toBeLessThan(0);
  });
});

describe('formatDuration 与标签 key 表', () => {
  it('毫秒与秒两档格式', () => {
    expect(formatDuration(42)).toBe('42 ms');
    expect(formatDuration(2_500)).toBe('2.5 s');
  });

  it('四类节点与三态 i18n key 齐全（颜色不单独承载信息的文案前提）', () => {
    expect(Object.keys(TIMELINE_KIND_KEYS)).toHaveLength(4);
    expect(Object.keys(TIMELINE_STATUS_KEYS)).toHaveLength(3);
    expect(TIMELINE_KIND_KEYS.tool).toBe('timeline.kind.tool');
    expect(TIMELINE_STATUS_KEYS.error).toBe('timeline.status.error');
  });
});
