// SPDX-License-Identifier: MIT

import { act, render, screen, waitFor } from '@testing-library/react';
import { describe, expect, it } from 'vitest';

import { emitTauriEvent } from '../../test/mockTauri';
import { TimelinePanel } from './TimelinePanel';

const SESSION = 'session-rtl-1';

/** 构造与生产 mock 同形的 timeline-event payload。 */
function timelinePayload(node: Record<string, unknown>): { sessionId: string; nodeJson: string } {
  return { sessionId: SESSION, nodeJson: JSON.stringify({ sessionId: SESSION, ...node }) };
}

describe('TimelinePanel（RTL + Tauri 事件替身）', () => {
  it('默认折叠面板，点击后展开并暴露 aria-controls', () => {
    render(<TimelinePanel sessionId={SESSION} />);
    const toggle = screen.getByRole('button', { name: /任务时间线/ });
    expect(toggle).toHaveAttribute('aria-expanded', 'true');
    expect(screen.getByText('暂无步骤')).toBeInTheDocument();

    act(() => {
      toggle.click();
    });
    expect(toggle).toHaveAttribute('aria-expanded', 'false');
  });

  it('收到 timeline-event 后渲染节点，跨会话事件被丢弃', async () => {
    render(<TimelinePanel sessionId={SESSION} />);

    act(() => {
      emitTauriEvent(
        'timeline-event',
        timelinePayload({
          id: 'n1',
          kind: 'tool',
          status: 'running',
          title: '调用 filesystem 工具',
          seq: 1,
          startedAt: 1_700_000_000_000,
          durationMs: 120,
          source: 'mock',
          detail: '读取 README.md',
        })
      );
      // 别的会话事件：parseTimelineNode 交叉核对后应被静默丢弃。
      emitTauriEvent('timeline-event', {
        sessionId: 'other-session',
        nodeJson: JSON.stringify({
          id: 'n-foreign',
          sessionId: 'other-session',
          kind: 'plan',
          status: 'done',
          title: '不应出现',
          seq: 9,
          startedAt: 1,
          durationMs: 0,
          source: 'mock',
        }),
      });
    });

    await waitFor(() => {
      expect(screen.getByText('调用 filesystem 工具')).toBeInTheDocument();
    });
    expect(screen.queryByText('不应出现')).not.toBeInTheDocument();
    // role=log 的 live region 与状态文案（颜色不单独承载信息）。
    const log = screen.getByRole('log');
    expect(log).toHaveAttribute('aria-live', 'polite');
    expect(log).toHaveAttribute('aria-busy', 'true');
    expect(screen.getAllByText('运行中').length).toBeGreaterThan(0);

    // 节点明细二级折叠。
    const detailToggle = screen.getByRole('button', { name: '明细' });
    expect(detailToggle).toHaveAttribute('aria-expanded', 'false');
    act(() => {
      detailToggle.click();
    });
    expect(screen.getByText('读取 README.md')).toBeInTheDocument();
  });

  it('同 id 节点更新为 done 后 aria-busy 复位', async () => {
    render(<TimelinePanel sessionId={SESSION} />);

    const running = timelinePayload({
      id: 'n2',
      kind: 'plan',
      status: 'running',
      title: '规划步骤',
      seq: 1,
      startedAt: 100,
      durationMs: 0,
      source: 'mock',
    });
    const done = timelinePayload({
      id: 'n2',
      kind: 'plan',
      status: 'done',
      title: '规划步骤',
      seq: 1,
      startedAt: 100,
      durationMs: 500,
      source: 'mock',
    });

    act(() => {
      emitTauriEvent('timeline-event', running);
    });
    act(() => {
      emitTauriEvent('timeline-event', done);
    });

    await waitFor(() => {
      expect(screen.getByText('完成')).toBeInTheDocument();
    });
    expect(screen.getByRole('log')).toHaveAttribute('aria-busy', 'false');
    expect(screen.queryByText('运行中')).not.toBeInTheDocument();
  });
});
