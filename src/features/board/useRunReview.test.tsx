// SPDX-License-Identifier: MIT

import { act, renderHook, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it } from 'vitest';
import type { ReactNode } from 'react';

import { I18nProvider } from '../../lib/i18n';
import { getTauriCalls, mockTauriCommand, resetMockTauriRuntime } from '../../test/mockTauri';
import { useRunReview } from './useRunReview';

const RUN_ID = 'run-7';

function renderHookWithI18n<T>(callback: () => T) {
  function wrapper({ children }: { children: ReactNode }): React.JSX.Element {
    return <I18nProvider>{children}</I18nProvider>;
  }
  return renderHook(callback, { wrapper });
}

function checkpoint(id: string, label: string) {
  return { id, runId: RUN_ID, label, createdAt: 1000 };
}

describe('useRunReview（按 run 隔离的检查点/diff/回滚编排）', () => {
  beforeEach(() => {
    resetMockTauriRuntime();
  });

  it('首载按 runId 拉取该 run 的检查点列表，并透传 runId 参数', async () => {
    mockTauriCommand('list_run_checkpoints', () => [checkpoint('rcp-1', '基线')]);

    const { result } = renderHookWithI18n(() => useRunReview(RUN_ID));

    await waitFor(() => expect(result.current.state).toBe('ready'));
    expect(result.current.checkpoints).toHaveLength(1);
    expect(result.current.checkpoints[0]?.id).toBe('rcp-1');
    expect(getTauriCalls('list_run_checkpoints')[0]?.args).toEqual({ runId: RUN_ID });
  });

  it('选中检查点后带 runId+checkpointId 拉 diff，空选清空', async () => {
    mockTauriCommand('list_run_checkpoints', () => [checkpoint('rcp-1', '基线')]);
    mockTauriCommand('diff_run_checkpoint', () => 'diff --git a/a.txt b/a.txt\n+one');

    const { result } = renderHookWithI18n(() => useRunReview(RUN_ID));
    await waitFor(() => expect(result.current.state).toBe('ready'));

    act(() => result.current.selectCheckpoint('rcp-1'));
    await waitFor(() => expect(result.current.diffText).toContain('+one'));
    expect(getTauriCalls('diff_run_checkpoint')[0]?.args).toEqual({
      runId: RUN_ID,
      checkpointId: 'rcp-1',
    });

    act(() => result.current.selectCheckpoint(''));
    await waitFor(() => expect(result.current.diffText).toBe(''));
  });

  it('创建检查点成功后重拉列表，空标签前端拦截不打 IPC', async () => {
    mockTauriCommand('list_run_checkpoints', () => [checkpoint('rcp-1', '基线')]);
    mockTauriCommand('create_run_checkpoint', () => ({
      id: 'rcp-2',
      runId: RUN_ID,
      label: '动作前',
      createdAt: 2000,
      commit: 'abc',
    }));

    const { result } = renderHookWithI18n(() => useRunReview(RUN_ID));
    await waitFor(() => expect(result.current.state).toBe('ready'));

    // 空标签：拦截，不发起 create。
    const blocked = await act(async () => result.current.createCheckpoint('   '));
    expect(blocked).toBe(false);
    expect(getTauriCalls('create_run_checkpoint')).toHaveLength(0);

    const ok = await act(async () => result.current.createCheckpoint('动作前'));
    expect(ok).toBe(true);
    expect(getTauriCalls('create_run_checkpoint')[0]?.args).toEqual({
      runId: RUN_ID,
      label: '动作前',
    });
    // 创建后重拉列表（list 至少调用两次）。
    expect(getTauriCalls('list_run_checkpoints').length).toBeGreaterThanOrEqual(2);
  });

  it('回滚带 runId+checkpointId，成功后记录结果并刷新 diff/列表', async () => {
    mockTauriCommand('list_run_checkpoints', () => [checkpoint('rcp-1', '基线')]);
    mockTauriCommand('diff_run_checkpoint', () => '');
    mockTauriCommand('rollback_run_checkpoint', () => ({
      checkpointId: 'rcp-1',
      runId: RUN_ID,
      trackedFiles: 3,
      byteIdentical: true,
    }));

    const { result } = renderHookWithI18n(() => useRunReview(RUN_ID));
    await waitFor(() => expect(result.current.state).toBe('ready'));

    const ok = await act(async () => result.current.rollback('rcp-1'));
    expect(ok).toBe(true);
    expect(getTauriCalls('rollback_run_checkpoint')[0]?.args).toEqual({
      runId: RUN_ID,
      checkpointId: 'rcp-1',
    });
    expect(result.current.lastRollback).toMatchObject({
      checkpointId: 'rcp-1',
      runId: RUN_ID,
      byteIdentical: true,
    });
  });

  it('列表加载失败转入 error 态并清空检查点', async () => {
    mockTauriCommand('list_run_checkpoints', () => {
      throw new Error('boom');
    });

    const { result } = renderHookWithI18n(() => useRunReview(RUN_ID));
    await waitFor(() => expect(result.current.state).toBe('error'));
    expect(result.current.checkpoints).toHaveLength(0);
    expect(result.current.error).toContain('boom');
  });
});
