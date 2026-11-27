// SPDX-License-Identifier: MIT

import { act, renderHook, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it } from 'vitest';
import type { ReactNode } from 'react';

import { I18nProvider } from '../../lib/i18n';
import { getTauriCalls, mockTauriCommand, resetMockTauriRuntime } from '../../test/mockTauri';
import { useCheckpoints } from './useCheckpoints';

const SESSION_ID = 'sess-1';

function renderHookWithI18n<T>(callback: () => T) {
  function wrapper({ children }: { children: ReactNode }): React.JSX.Element {
    return <I18nProvider>{children}</I18nProvider>;
  }
  return renderHook(callback, { wrapper });
}

function checkpoint(id: string, label: string) {
  return { id, sessionId: SESSION_ID, label, createdAt: 1000 };
}
function snapshot(id: string, label: string) {
  return {
    id,
    sessionId: SESSION_ID,
    label,
    sourceDir: 'C:\\work',
    fileCount: 2,
    createdAt: 2000,
  };
}

describe('useCheckpoints（检查点/快照数据编排）', () => {
  beforeEach(() => {
    resetMockTauriRuntime();
  });

  it('首载并发拉取检查点与目录快照两个列表', async () => {
    mockTauriCommand('list_checkpoints', () => [checkpoint('cp-1', '检查点一')]);
    mockTauriCommand('list_directory_snapshots', () => [snapshot('ds-1', '快照一')]);

    const { result } = renderHookWithI18n(() => useCheckpoints(SESSION_ID));

    await waitFor(() => expect(result.current.state).toBe('ready'));
    expect(result.current.checkpoints).toHaveLength(1);
    expect(result.current.snapshots).toHaveLength(1);
    expect(result.current.checkpoints[0]?.id).toBe('cp-1');
    expect(getTauriCalls('list_checkpoints')[0]?.args).toEqual({ sessionId: SESSION_ID });
    expect(getTauriCalls('list_directory_snapshots')[0]?.args).toEqual({
      sessionId: SESSION_ID,
    });
  });

  it('选中检查点后拉取 diff，空选清空', async () => {
    mockTauriCommand('list_checkpoints', () => [checkpoint('cp-1', '检查点一')]);
    mockTauriCommand('list_directory_snapshots', () => []);
    mockTauriCommand('diff_checkpoint', () => 'diff --git a/x b/x\n+line');

    const { result } = renderHookWithI18n(() => useCheckpoints(SESSION_ID));
    await waitFor(() => expect(result.current.state).toBe('ready'));

    act(() => result.current.selectCheckpoint('cp-1'));
    await waitFor(() => expect(result.current.diffText).toContain('+line'));
    expect(getTauriCalls('diff_checkpoint')[0]?.args).toEqual({
      sessionId: SESSION_ID,
      checkpointId: 'cp-1',
    });

    act(() => result.current.selectCheckpoint(''));
    await waitFor(() => expect(result.current.diffText).toBe(''));
  });

  it('创建检查点成功后重拉检查点列表，空标签被前端拦截', async () => {
    let cpCount = 0;
    mockTauriCommand('list_checkpoints', () => {
      cpCount += 1;
      return cpCount === 1 ? [] : [checkpoint('cp-new', '新检查点')];
    });
    mockTauriCommand('list_directory_snapshots', () => []);
    mockTauriCommand('create_checkpoint', () => ({
      id: 'cp-new',
      sessionId: SESSION_ID,
      label: '新检查点',
      createdAt: 3000,
      commit: 'abc',
    }));

    const { result } = renderHookWithI18n(() => useCheckpoints(SESSION_ID));
    await waitFor(() => expect(result.current.state).toBe('ready'));

    const okBlank = await actAsync(() => result.current.createCheckpoint('   '));
    expect(okBlank).toBe(false);
    expect(getTauriCalls('create_checkpoint')).toHaveLength(0);

    const ok = await actAsync(() => result.current.createCheckpoint('新检查点'));
    expect(ok).toBe(true);
    await waitFor(() => expect(result.current.checkpoints).toHaveLength(1));
    expect(getTauriCalls('create_checkpoint')[0]?.args).toEqual({
      sessionId: SESSION_ID,
      label: '新检查点',
    });
  });

  it('回滚检查点返回字节对拍结果并刷新列表与 diff', async () => {
    mockTauriCommand('list_checkpoints', () => [checkpoint('cp-1', '检查点一')]);
    mockTauriCommand('list_directory_snapshots', () => []);
    mockTauriCommand('diff_checkpoint', () => '');
    mockTauriCommand('rollback_checkpoint', () => ({
      checkpointId: 'cp-1',
      trackedFiles: 3,
      byteIdentical: true,
    }));

    const { result } = renderHookWithI18n(() => useCheckpoints(SESSION_ID));
    await waitFor(() => expect(result.current.state).toBe('ready'));
    act(() => result.current.selectCheckpoint('cp-1'));
    await waitFor(() => expect(result.current.selectedCheckpointId).toBe('cp-1'));

    const ok = await actAsync(() => result.current.rollbackCheckpoint('cp-1'));
    expect(ok).toBe(true);
    await waitFor(() => expect(result.current.lastRollback).not.toBeNull());
    expect(result.current.lastRollback?.kind).toBe('checkpoint');
    if (result.current.lastRollback?.kind === 'checkpoint') {
      expect(result.current.lastRollback.result.byteIdentical).toBe(true);
      expect(result.current.lastRollback.result.trackedFiles).toBe(3);
    }
  });

  it('回滚目录快照返回快照型结果', async () => {
    mockTauriCommand('list_checkpoints', () => []);
    mockTauriCommand('list_directory_snapshots', () => [snapshot('ds-1', '快照一')]);
    mockTauriCommand('rollback_directory_snapshot', () => ({
      snapshotId: 'ds-1',
      filesRestored: 5,
      byteIdentical: true,
    }));

    const { result } = renderHookWithI18n(() => useCheckpoints(SESSION_ID));
    await waitFor(() => expect(result.current.state).toBe('ready'));

    const ok = await actAsync(() => result.current.rollbackSnapshot('ds-1'));
    expect(ok).toBe(true);
    await waitFor(() => expect(result.current.lastRollback).not.toBeNull());
    expect(result.current.lastRollback?.kind).toBe('snapshot');
    if (result.current.lastRollback?.kind === 'snapshot') {
      expect(result.current.lastRollback.result.filesRestored).toBe(5);
    }
  });
});

/** 在 act 内取 Promise 决议值，避免 act 警告并拿到布尔返回。 */
async function actAsync(fn: () => Promise<boolean>): Promise<boolean> {
  let value = false;
  await act(async () => {
    value = await fn();
  });
  return value;
}
