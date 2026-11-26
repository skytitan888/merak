// SPDX-License-Identifier: MIT

import { act, renderHook, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it } from 'vitest';

import { emitTauriEvent, mockTauriCommand, resetMockTauriRuntime } from '../../test/mockTauri';
import { useTimeline } from './useTimeline';

const SESSION = 'session-history-1';

/** 构造与 Rust TimelineNode serde camelCase 同形的 nodeJson 字符串。 */
function nodeJson(overrides: Record<string, unknown>): string {
  return JSON.stringify({
    id: 'n0',
    sessionId: SESSION,
    kind: 'tool',
    status: 'done',
    title: '历史步骤',
    seq: 0,
    startedAt: 1_000,
    durationMs: 10,
    source: 'fs',
    ...overrides,
  });
}

describe('useTimeline（挂载重放 + 实时事件合并）', () => {
  beforeEach(() => {
    resetMockTauriRuntime();
  });

  it('挂载时拉取历史节点并按 seq 渲染，命令带正确 sessionId', async () => {
    mockTauriCommand('list_timeline_nodes', (args) => {
      expect(args?.sessionId).toBe(SESSION);
      return Promise.resolve([
        nodeJson({ id: 'h1', seq: 0, title: '历史步骤 1' }),
        nodeJson({ id: 'h2', seq: 1, title: '历史步骤 2' }),
        // 脏数据/跨会话节点应被零信任解析丢弃。
        '{not-json',
        JSON.stringify({
          id: 'foreign',
          sessionId: 'other',
          kind: 'plan',
          status: 'done',
          title: 'x',
          seq: 9,
          startedAt: 1,
          durationMs: 0,
          source: 'fs',
        }),
      ]);
    });

    const { result } = renderHook(() => useTimeline(SESSION));

    await waitFor(() => {
      expect(result.current.nodes).toHaveLength(2);
    });
    expect(result.current.nodes.map((n) => n.title)).toEqual(['历史步骤 1', '历史步骤 2']);
  });

  it('历史重放后实时事件按 id upsert 合并，不产生重复', async () => {
    mockTauriCommand('list_timeline_nodes', () =>
      Promise.resolve([nodeJson({ id: 'h1', seq: 0, status: 'running', title: '运行中步骤' })])
    );

    const { result } = renderHook(() => useTimeline(SESSION));
    await waitFor(() => {
      expect(result.current.nodes).toHaveLength(1);
    });

    act(() => {
      emitTauriEvent('timeline-event', {
        sessionId: SESSION,
        nodeJson: nodeJson({ id: 'h1', seq: 0, status: 'done', title: '运行中步骤' }),
      });
    });

    expect(result.current.nodes).toHaveLength(1);
    expect(result.current.nodes[0]?.status).toBe('done');
  });

  it('clear 清空当前会话节点', async () => {
    mockTauriCommand('list_timeline_nodes', () =>
      Promise.resolve([nodeJson({ id: 'h1', seq: 0 })])
    );

    const { result } = renderHook(() => useTimeline(SESSION));
    await waitFor(() => {
      expect(result.current.nodes).toHaveLength(1);
    });

    act(() => {
      result.current.clear();
    });
    expect(result.current.nodes).toHaveLength(0);
  });
});
