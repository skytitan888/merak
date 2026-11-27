// SPDX-License-Identifier: MIT

import { act, renderHook, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it } from 'vitest';
import type { ReactNode } from 'react';

import { I18nProvider } from '../../lib/i18n';
import { getTauriCalls, mockTauriCommand, resetMockTauriRuntime } from '../../test/mockTauri';
import type { AuditEvent, SessionSummary } from '../../lib/ipc';
import { useAuditChain } from './useAuditChain';

const sessionA: SessionSummary = {
  id: 's-a',
  title: '任务 A',
  createdAt: 1_000,
  updatedAt: 2_000,
  messageCount: 3,
  archived: false,
};
const sessionB: SessionSummary = {
  id: 's-b',
  title: '任务 B',
  createdAt: 1_100,
  updatedAt: 1_500,
  messageCount: 1,
  archived: false,
};

function auditEvent(overrides: Partial<AuditEvent>): AuditEvent {
  return {
    id: 'e1',
    ts: 100,
    action: 'tool_call',
    target: 'mcp.local.echo',
    decision: 'ask',
    result: 'pending',
    sessionId: 's-a',
    checkpointId: null,
    ...overrides,
  };
}

// useAuditChain 内部经 useI18n 取校验文案，renderHook 须包 I18nProvider（jsdom 下默认英文 locale）。
function renderHookWithI18n<T>(callback: () => T) {
  function wrapper({ children }: { children: ReactNode }): React.JSX.Element {
    return <I18nProvider>{children}</I18nProvider>;
  }
  return renderHook(callback, { wrapper });
}

describe('useAuditChain（任务审计链）', () => {
  beforeEach(() => {
    resetMockTauriRuntime();
  });

  it('首载拉会话列表并默认选最近会话，再拉该会话的因果正序动作链', async () => {
    mockTauriCommand('list_sessions', () => Promise.resolve([sessionA, sessionB]));
    mockTauriCommand('query_task_audit_chain', (args) => {
      expect(args?.sessionId).toBe('s-a');
      expect(args?.action).toBeNull();
      return Promise.resolve([
        auditEvent({ id: 'c1', decision: 'ask', result: 'pending' }),
        auditEvent({ id: 'c2', ts: 200, action: 'tool_call', decision: 'allow', result: 'ok' }),
      ]);
    });

    const { result } = renderHookWithI18n(() => useAuditChain());

    await waitFor(() => {
      expect(result.current.state).toBe('ready');
    });
    expect(result.current.sessions).toHaveLength(2);
    expect(result.current.selectedSessionId).toBe('s-a');
    expect(result.current.chain.map((e) => e.id)).toEqual(['c1', 'c2']);
  });

  it('切换会话重新拉对应动作链；无会话时不打链查询且视为就绪', async () => {
    mockTauriCommand('list_sessions', () => Promise.resolve([sessionA, sessionB]));
    mockTauriCommand('query_task_audit_chain', (args) =>
      Promise.resolve(
        args?.sessionId === 's-b'
          ? [auditEvent({ id: 'b1', sessionId: 's-b' })]
          : [auditEvent({ id: 'a1' })]
      )
    );

    const { result } = renderHookWithI18n(() => useAuditChain());
    await waitFor(() => expect(result.current.state).toBe('ready'));

    act(() => {
      result.current.selectSession('s-b');
    });
    await waitFor(() => {
      expect(result.current.chain.map((e) => e.id)).toEqual(['b1']);
    });
    expect(result.current.selectedSessionId).toBe('s-b');

    // 空列表场景：单独一个 hook 实例，无会话时 chain 为空、state 直接 ready、不调用链命令。
    resetMockTauriRuntime();
    mockTauriCommand('list_sessions', () => Promise.resolve([]));
    const empty = renderHookWithI18n(() => useAuditChain());
    await waitFor(() => expect(empty.result.current.state).toBe('ready'));
    expect(empty.result.current.chain).toHaveLength(0);
    expect(getTauriCalls('query_task_audit_chain')).toHaveLength(0);
  });

  it('导出动作链下推正确参数并回传路径与行数；空路径被前端拦截不打 IPC', async () => {
    mockTauriCommand('list_sessions', () => Promise.resolve([sessionA]));
    mockTauriCommand('query_task_audit_chain', () => Promise.resolve([auditEvent({})]));
    mockTauriCommand('export_task_audit_jsonl', (args) => {
      expect(args?.sessionId).toBe('s-a');
      expect(args?.path).toBe('C:\\audit\\task.jsonl');
      return Promise.resolve({ path: args?.path, count: 1 });
    });

    const { result } = renderHookWithI18n(() => useAuditChain());
    await waitFor(() => expect(result.current.state).toBe('ready'));

    // 空路径：前端校验拦截，不产生 IPC 调用，返回 null 并给出错误。
    const blocked = await actAsync(() => result.current.exportChain('   '));
    expect(blocked).toBeNull();
    expect(result.current.exportError).not.toBeNull();
    expect(getTauriCalls('export_task_audit_jsonl')).toHaveLength(0);

    act(() => {
      result.current.clearExportError();
    });
    const exported = await actAsync(() => result.current.exportChain('C:\\audit\\task.jsonl'));
    expect(exported).toEqual({ path: 'C:\\audit\\task.jsonl', count: 1 });
    expect(result.current.lastExport?.count).toBe(1);
    expect(result.current.exportBusy).toBe(false);
    expect(getTauriCalls('export_task_audit_jsonl')).toHaveLength(1);
  });
});

/** 在 act 内执行异步动作并取回 resolve 值（避免 act 警告）。 */
async function actAsync<T>(fn: () => Promise<T>): Promise<T> {
  let value: T;
  await act(async () => {
    value = await fn();
  });
  return value!;
}
