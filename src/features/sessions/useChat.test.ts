// SPDX-License-Identifier: MIT

import { act, renderHook, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { getTauriCalls, mockTauriCommand } from '../../test/mockTauri';
import type { ChatMessage, MessagePage } from '../../lib/ipc';
import { useChat } from './useChat';

function chatMessage(id: string, role: 'user' | 'assistant', content: string): ChatMessage {
  return { id, sessionId: 's1', role, content, createdAt: 1_000 };
}

function page(messages: ChatMessage[], offset: number, hasMore: boolean): MessagePage {
  return { messages, total: 42, limit: 20, offset, hasMore };
}

describe('useChat 历史分页（M1S23）', () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it('首载拉最新一页（offset 0），按 hasMore 暴露翻页状态', async () => {
    const latest = [chatMessage('m39', 'user', '最新'), chatMessage('m40', 'assistant', '回复')];
    mockTauriCommand('get_session_messages_page', (): MessagePage => page(latest, 0, true));

    const { result } = renderHook(() => useChat({ sessionId: 's1' }));

    await waitFor(() => expect(result.current.loadingHistory).toBe(false));
    expect(result.current.messages.map((m) => m.id)).toEqual(['m39', 'm40']);
    expect(result.current.hasMoreHistory).toBe(true);
    expect(result.current.loadingOlder).toBe(false);
    const firstCall = getTauriCalls('get_session_messages_page')[0];
    expect(firstCall?.args).toEqual({ sessionId: 's1', page: { limit: 20, offset: 0 } });
  });

  it('loadOlder 以已加载条数为 offset 拉更早页并前插，hasMore=false 后停止', async () => {
    const latest = [chatMessage('m39', 'user', '最新'), chatMessage('m40', 'assistant', '回复')];
    const older = [chatMessage('m1', 'user', '更早'), chatMessage('m2', 'assistant', '早期回复')];
    mockTauriCommand('get_session_messages_page', (args): MessagePage => {
      const offset = (args as { page: { offset: number } }).page.offset;
      return offset === 0 ? page(latest, 0, true) : page(older, 2, false);
    });

    const { result } = renderHook(() => useChat({ sessionId: 's1' }));
    await waitFor(() => expect(result.current.loadingHistory).toBe(false));

    await act(async () => {
      await result.current.loadOlder();
    });

    // 更早一页整体前插，顺序保持时间正序。
    expect(result.current.messages.map((m) => m.id)).toEqual(['m1', 'm2', 'm39', 'm40']);
    expect(result.current.hasMoreHistory).toBe(false);
    expect(result.current.loadingOlder).toBe(false);
    const calls = getTauriCalls('get_session_messages_page');
    expect(calls[1]?.args).toEqual({ sessionId: 's1', page: { limit: 20, offset: 2 } });
  });

  it('没有更早历史时 loadOlder 不发起 IPC', async () => {
    const only = [chatMessage('m1', 'user', '唯一')];
    mockTauriCommand('get_session_messages_page', (): MessagePage => page(only, 0, false));

    const { result } = renderHook(() => useChat({ sessionId: 's1' }));
    await waitFor(() => expect(result.current.loadingHistory).toBe(false));

    await act(async () => {
      await result.current.loadOlder();
    });

    expect(getTauriCalls('get_session_messages_page')).toHaveLength(1);
  });

  it('切换会话重置分页偏移并重新从 offset 0 挂载', async () => {
    mockTauriCommand('get_session_messages_page', (args): MessagePage => {
      const sessionId = (args as { sessionId: string }).sessionId;
      return page([chatMessage(`${sessionId}-m`, 'user', sessionId)], 0, false);
    });

    const { result, rerender } = renderHook(({ sessionId }) => useChat({ sessionId }), {
      initialProps: { sessionId: 's1' },
    });
    await waitFor(() => expect(result.current.loadingHistory).toBe(false));
    expect(result.current.messages[0]?.id).toBe('s1-m');

    rerender({ sessionId: 's2' });
    await waitFor(() => expect(result.current.messages[0]?.id).toBe('s2-m'));
    const lastCall = getTauriCalls('get_session_messages_page').at(-1);
    expect(lastCall?.args).toEqual({ sessionId: 's2', page: { limit: 20, offset: 0 } });
  });
});
