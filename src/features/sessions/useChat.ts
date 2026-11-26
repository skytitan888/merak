// SPDX-License-Identifier: MIT

/**
 * 对话状态 hook（E4S4 流式 + E4S5 持久化）。
 *
 * 严格走事件总线：发送只调用 `ipc.sendMessage`（立即返回），所有流式内容经
 * streamChunk/streamDone/streamError 三个强类型事件回流，本 hook 负责把 delta 累积成消息。
 * E4S5 起会话受控：
 * - `sessionId` 由父组件（ChatView）管理，切换/新建即挂载历史消息（`ipc.getSessionMessages`）。
 * - 用户消息在后端命令层落库、assistant 完整回复在流收尾落库；本 hook 只维护渲染态，
 *   流结束通过 `onMessagesSettled` 通知父组件重拉会话摘要（标题/计数/排序）。
 * 设计约束：
 * - 状态更新全部用函数式 setState，事件回调经 useEvent 的 ref 始终拿到最新实现，无过期闭包。
 * - 非 Tauri 环境（浏览器预览）不抛桥错误，转为可展示的 error 状态。
 */
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';

import { useEvent } from '../../lib/events/useEvent';
import { ipc, isTauriRuntime } from '../../lib/ipc';
import type { ChatMessage } from '../../lib/ipc';

/** 单页历史消息条数（M1S23）：首载拉最新一页，滚动到顶再按 offset 向更早翻页。 */
const PAGE_SIZE = 20;

export type UiMessageStatus = 'streaming' | 'done' | 'error';

export interface UiMessage {
  id: string;
  role: 'user' | 'assistant';
  content: string;
  status: UiMessageStatus;
  /** assistant 流失败时的稳定错误码（provider.* / chat.* / session.*），供错误态展示与文档链接。 */
  errorCode?: string;
  errorMessage?: string;
}

export type ChatStatus = 'idle' | 'streaming';

export interface UseChatOptions {
  /** 当前受控会话 id；变化时重新挂载该会话的持久化历史。 */
  sessionId: string;
  /** 一次流收尾（done/error/命令失败）后的回调，父组件据此刷新会话摘要列表。 */
  onMessagesSettled?: () => void;
}

export interface UseChatResult {
  messages: UiMessage[];
  status: ChatStatus;
  /** 最近一次流错误的人类可读摘要（发送新消息时清空）。 */
  error: string | null;
  /** 历史挂载状态：切换会话时给 MessageList 一个可访问的忙碌指示。 */
  loadingHistory: boolean;
  /** 是否还有更早的历史消息可翻页。 */
  hasMoreHistory: boolean;
  /** 正在向更早的历史翻页（滚动到顶触发）。 */
  loadingOlder: boolean;
  /** 加载更早一页并前插到消息列表。 */
  loadOlder: () => Promise<void>;
  send: (content: string) => Promise<void>;
  cancel: () => void;
  retry: () => Promise<void>;
  canRetry: boolean;
}

const OUTSIDE_TAURI_HINT =
  'Native bridge unavailable. Run `pnpm tauri:dev`; plain browser preview has no IPC.';

/** 持久化消息 → 渲染消息（历史消息恒为 done；system/tool 在 M0 不渲染，过滤掉）。 */
function toUiMessage(msg: ChatMessage): UiMessage | null {
  if (msg.role !== 'user' && msg.role !== 'assistant') {
    return null;
  }
  return {
    id: msg.id,
    role: msg.role,
    content: msg.content,
    status: 'done',
  };
}

export function useChat({ sessionId, onMessagesSettled }: UseChatOptions): UseChatResult {
  const [messages, setMessages] = useState<UiMessage[]>([]);
  const [status, setStatus] = useState<ChatStatus>('idle');
  const [error, setError] = useState<string | null>(null);
  const [loadingHistory, setLoadingHistory] = useState(false);
  const [loadingOlder, setLoadingOlder] = useState(false);
  const [hasMoreHistory, setHasMoreHistory] = useState(false);
  // 已加载历史的最新偏移（offset 从最新消息起算），翻页时累加；切会话随 effect 重置。
  const loadedCountRef = useRef(0);

  // 事件处理器里需要定位"当前流式 assistant 消息"，用 ref 而非 state，避免监听 effect 重建。
  // 注意：ref 只在事件回调/命令（渲染期之外）读写，禁止在组件体直接赋值（react-hooks 规则）。
  const streamingIdRef = useRef<string | null>(null);
  const idSeqRef = useRef(0);
  // 最新回调放 ref，供事件处理器调用而无需重建订阅（ref 写入只在 effect 内，不碰渲染期）。
  const settledRef = useRef(onMessagesSettled);
  useEffect(() => {
    settledRef.current = onMessagesSettled;
  }, [onMessagesSettled]);

  const nextId = useCallback((role: 'user' | 'assistant'): string => {
    idSeqRef.current += 1;
    return `${role}-local-${idSeqRef.current}`;
  }, []);

  const finalizeStream = useCallback((updater: (msg: UiMessage) => UiMessage) => {
    const targetId = streamingIdRef.current;
    streamingIdRef.current = null;
    if (targetId) {
      setMessages((prev) => prev.map((m) => (m.id === targetId ? updater(m) : m)));
    }
    setStatus('idle');
    settledRef.current?.();
  }, []);

  // 会话切换：挂载最新一页持久化历史（异步 effect，setState 全在 await 之后并配 cancelled 清理）。
  useEffect(() => {
    let cancelled = false;
    if (!isTauriRuntime()) {
      // 浏览器预览无桥：重置为空白对话，发送时由 OUTSIDE_TAURI_HINT 收敛。
      // 经一次微任务再 setState，避免 effect 体同步写状态触发级联渲染（react-hooks 规则）。
      void Promise.resolve().then(() => {
        if (cancelled) return;
        streamingIdRef.current = null;
        loadedCountRef.current = 0;
        setMessages([]);
        setError(null);
        setStatus('idle');
        setLoadingHistory(false);
        setLoadingOlder(false);
        setHasMoreHistory(false);
      });
      return () => {
        cancelled = true;
      };
    }
    async function load(): Promise<void> {
      // 切换会话先置加载态并清空上一轮的渲染态（在异步函数体内，非 effect 同步路径）。
      setLoadingHistory(true);
      streamingIdRef.current = null;
      loadedCountRef.current = 0;
      setMessages([]);
      setError(null);
      setStatus('idle');
      setLoadingOlder(false);
      try {
        const page = await ipc.getSessionMessagesPage(sessionId, {
          limit: PAGE_SIZE,
          offset: 0,
        });
        if (cancelled) return;
        loadedCountRef.current = page.messages.length;
        setHasMoreHistory(page.hasMore);
        setMessages(page.messages.map(toUiMessage).filter((m): m is UiMessage => m !== null));
      } catch (e) {
        if (!cancelled) {
          const appError = e as { code?: string; message?: string };
          setError(appError.message ?? appError.code ?? String(e));
        }
      } finally {
        if (!cancelled) {
          setLoadingHistory(false);
        }
      }
    }
    void load();
    return () => {
      cancelled = true;
    };
  }, [sessionId]);

  // 滚动到顶时加载更早一页并前插（offset 从最新消息起算，已加载条数即下一页偏移）。
  const loadOlder = useCallback(async (): Promise<void> => {
    if (!isTauriRuntime() || loadingOlder || !hasMoreHistory) {
      return;
    }
    setLoadingOlder(true);
    try {
      const offset = loadedCountRef.current;
      const page = await ipc.getSessionMessagesPage(sessionId, {
        limit: PAGE_SIZE,
        offset,
      });
      const older = page.messages.map(toUiMessage).filter((m): m is UiMessage => m !== null);
      loadedCountRef.current = offset + page.messages.length;
      setHasMoreHistory(page.hasMore);
      // 后端按正序窗口返回，更早一页整体前插到当前列表之前。
      setMessages((prev) => [...older, ...prev]);
    } catch (e) {
      const appError = e as { code?: string; message?: string };
      setError(appError.message ?? appError.code ?? String(e));
    } finally {
      setLoadingOlder(false);
    }
  }, [hasMoreHistory, loadingOlder, sessionId]);

  // ───────────────────────── 事件总线订阅（频道名来自生成绑定） ─────────────────────────

  useEvent('streamChunkEvent', (payload) => {
    if (payload.sessionId !== sessionId || !streamingIdRef.current) {
      return;
    }
    const targetId = streamingIdRef.current;
    setMessages((prev) =>
      prev.map((m) => (m.id === targetId ? { ...m, content: m.content + payload.delta } : m))
    );
  });

  useEvent('streamDoneEvent', (payload) => {
    if (payload.sessionId !== sessionId) {
      return;
    }
    // 本地取消也走 StreamDone（后端约定取消不是错误），统一收尾为 done。
    finalizeStream((m) => ({ ...m, status: 'done' }));
  });

  useEvent('streamErrorEvent', (payload) => {
    if (payload.sessionId !== sessionId) {
      return;
    }
    const { code, message } = payload;
    setError(message || code);
    finalizeStream((m) => ({
      ...m,
      status: 'error',
      errorCode: code,
      errorMessage: message,
    }));
  });

  // ───────────────────────── 命令 ─────────────────────────

  const send = useCallback(
    async (raw: string): Promise<void> => {
      const content = raw.trim();
      if (!content || status === 'streaming') {
        return;
      }
      if (!isTauriRuntime()) {
        setError(OUTSIDE_TAURI_HINT);
        return;
      }

      const userMessage: UiMessage = {
        id: nextId('user'),
        role: 'user',
        content,
        status: 'done',
      };
      const assistantId = nextId('assistant');
      streamingIdRef.current = assistantId;
      setMessages((prev) => [
        ...prev,
        userMessage,
        { id: assistantId, role: 'assistant', content: '', status: 'streaming' },
      ]);
      setStatus('streaming');
      setError(null);

      try {
        // 用户消息在后端命令层落库；流式结果不在这里返回，成功/失败由 stream 事件收敛。
        await ipc.sendMessage(sessionId, content);
      } catch (e) {
        // 命令级失败（会话不存在、入参非法、同会话并发流等）：事件不会到来，就地收敛错误态。
        const appError = e as { code?: string; message?: string };
        const code = appError.code ?? 'chat.send_failed';
        const message = appError.message ?? String(e);
        setError(message);
        finalizeStream((m) => ({ ...m, status: 'error', errorCode: code, errorMessage: message }));
      }
    },
    [finalizeStream, nextId, sessionId, status]
  );

  const cancel = useCallback(() => {
    if (!isTauriRuntime()) {
      return;
    }
    // 后端翻转取消令牌后会发 StreamDone，由 done 事件收尾；这里不本地预判状态。
    void ipc.cancelStream(sessionId).catch((e: unknown) => {
      console.error('[useChat] cancelStream failed', e);
    });
  }, [sessionId]);

  const retry = useCallback(async (): Promise<void> => {
    if (status === 'streaming') {
      return;
    }
    const lastUser = [...messages].reverse().find((m) => m.role === 'user');
    if (!lastUser) {
      return;
    }
    // 丢弃末尾失败的 assistant 占位，再以相同内容重发（后端 mock 确定性回放）。
    setMessages((prev) => {
      const copy = [...prev];
      if (copy.length > 0 && copy[copy.length - 1]?.role === 'assistant') {
        copy.pop();
      }
      return copy;
    });
    await send(lastUser.content);
  }, [messages, send, status]);

  const canRetry = useMemo(
    () => status === 'idle' && messages[messages.length - 1]?.status === 'error',
    [messages, status]
  );

  return {
    messages,
    status,
    error,
    loadingHistory,
    hasMoreHistory,
    loadingOlder,
    loadOlder,
    send,
    cancel,
    retry,
    canRetry,
  };
}
