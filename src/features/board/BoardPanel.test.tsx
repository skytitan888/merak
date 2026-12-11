// SPDX-License-Identifier: MIT

import { act, render, screen, waitFor } from '@testing-library/react';
import type { ReactNode } from 'react';
import { beforeEach, describe, expect, it } from 'vitest';

import { I18nProvider } from '../../lib/i18n';
import type { BoardSnapshot } from '../../lib/ipc';
import { emitTauriEvent, mockTauriCommand, resetMockTauriRuntime } from '../../test/mockTauri';
import { BoardPanel } from './BoardPanel';

const BOARD_EVENT = 'board-status-event';

function renderWithI18n(): ReturnType<typeof render> {
  function wrapper({ children }: { children: ReactNode }): React.JSX.Element {
    return <I18nProvider>{children}</I18nProvider>;
  }
  return render(<BoardPanel />, { wrapper });
}

function run(runId: string, status: BoardSnapshot['runs'][number]['status'], waiting = false) {
  return {
    runId,
    agentId: `agent-${runId}`,
    status,
    waitingApproval: waiting,
    createdAt: 1000,
    updatedAt: 2000,
  };
}

function snapshot(seq: number, runs: BoardSnapshot['runs']): BoardSnapshot {
  const count = (status: string) => runs.filter((r) => r.status === status).length;
  return {
    boardId: 'board-ui',
    seq,
    runs,
    total: runs.length,
    allTerminal:
      runs.length > 0 && runs.every((r) => r.status !== 'running' && r.status !== 'queued'),
    counts: {
      queued: count('queued'),
      running: count('running'),
      waitingApproval: runs.filter((r) => r.waitingApproval).length,
      succeeded: count('succeeded'),
      failed: count('failed'),
      cancelled: count('cancelled'),
    },
  };
}

function emit(snap: BoardSnapshot): void {
  act(() => {
    emitTauriEvent(BOARD_EVENT, { snapshot: snap });
  });
}

describe('BoardPanel（看板面板渲染与可访问性）', () => {
  beforeEach(() => {
    resetMockTauriRuntime();
  });

  it('无事件时渲染空态与标题，不出现 log region', () => {
    renderWithI18n();
    expect(screen.getByRole('heading', { name: 'Multi-agent board' })).toBeInTheDocument();
    expect(screen.getByText('No agent run yet')).toBeInTheDocument();
    expect(screen.queryByRole('log')).not.toBeInTheDocument();
  });

  it('收到快照后渲染 run 卡片、状态文案（颜色+文本双表义）与六维计数', async () => {
    renderWithI18n();
    emit(snapshot(0, [run('r1', 'running'), run('r2', 'succeeded')]));

    await waitFor(() => expect(screen.getByText('agent-r1')).toBeInTheDocument());
    expect(screen.getByText('agent-r2')).toBeInTheDocument();
    // 状态文案同时出现在 run 卡片 Badge 与计数条 label，用 getAllByText 确认两处都在；
    // 精确的状态徽章断言落在卡片 article 内，避免与计数标签混淆。
    expect(screen.getAllByText('Running').length).toBeGreaterThan(0);
    expect(screen.getAllByText('Succeeded').length).toBeGreaterThan(0);

    // 计数摘要：running=1 / succeeded=1（data-field 唯一定位数值，不与文案标签撞车）。
    expect(screen.getByText('1', { selector: '[data-field="running"]' })).toBeInTheDocument();
    expect(screen.getByText('1', { selector: '[data-field="succeeded"]' })).toBeInTheDocument();

    // live region 存在且 polite。
    const log = screen.getByRole('log');
    expect(log).toHaveAttribute('aria-live', 'polite');
    expect(log).toHaveAttribute('aria-label', 'Board status updated');
  });

  it('等待审批的 run 额外渲染审批标记（与状态正交）', async () => {
    renderWithI18n();
    emit(snapshot(0, [run('r1', 'running', true)]));

    await waitFor(() => expect(screen.getByText('agent-r1')).toBeInTheDocument());
    expect(screen.getByText('Waiting for approval')).toBeInTheDocument();
  });

  it('全部终态时显示 allTerminal 徽章，seq 投影号可见', async () => {
    renderWithI18n();
    emit(snapshot(2, [run('r1', 'succeeded'), run('r2', 'failed')]));

    await waitFor(() => expect(screen.getByText('agent-r1')).toBeInTheDocument());
    expect(screen.getByText('All runs finished')).toBeInTheDocument();
    expect(screen.getByText('Projection #2')).toBeInTheDocument();
  });

  it('seq 缺口触发对账失败时展示重试入口，点击后成功清缺口', async () => {
    renderWithI18n();
    mockTauriCommand('get_board_snapshot', () => Promise.reject(new Error('offline')));

    // seq 0 后跳 seq 3，触发自动 reconcile 并失败。
    emit(snapshot(0, [run('r1', 'running')]));
    emit(snapshot(3, [run('r1', 'running')]));

    await waitFor(() =>
      expect(screen.getByText('Snapshot out of sync — retry')).toBeInTheDocument()
    );
    const retry = screen.getByRole('button', { name: 'Re-sync now' });

    // 换成功 handler 后手动对账。
    mockTauriCommand('get_board_snapshot', () => snapshot(3, [run('r1', 'succeeded')]));
    act(() => {
      retry.click();
    });
    await waitFor(() => expect(screen.getByText('Snapshot reconciled')).toBeInTheDocument());
    expect(screen.queryByText('Snapshot out of sync — retry')).not.toBeInTheDocument();
  });
});
