/**
 * 对话状态 hook（E4S4）。
 *
 * 严格走事件总线：发送只调用 `ipc.sendMessage`（立即返回），所有流式内容经
 * streamChunk/streamDone/streamError 三个强类型事件回流，本 hook 负责把 delta 累积成消息。
 * 设计约束：
 * - 单会话（M0）：session id 在 hook 生命周期内稳定；多会话持久化是 E4S5。
 * - 状态更新全部用函数式 setState，事件回调经 useEvent 的 ref 始终拿到最新实现，无过期闭包。
 * - 非 Tauri 环境（浏览器预览）不抛桥错误，转为可展示的 error 状态。
 */
import { useCallback, useMemo, useRef, useState } from 'react';

import { useEvent } from '../../lib/events/useEvent';
import { ipc, isTauriRuntime } from '../../lib/ipc';

export type UiMessageStatus = 'streaming' | 'done' | 'error';

export interface UiMessage {
  id: string;
  role: 'user' | 'assistant';
  content: string;
  status: UiMessageStatus;
  /** assistant 流失败时的稳定错误码（provider.* / chat.*），供错误态展示与文档链接。 */
  errorCode?: string;
  errorMessage?: string;
}

export type ChatStatus = 'idle' | 'streaming';

export interface UseChatResult {
  messages: UiMessage[];
  status: ChatStatus;
  /** 最近一次流错误的人类可读摘要（发送新消息时清空）。 */
  error: string | null;
  send: (content: string) => Promise<void>;
  cancel: () => void;
  retry: () => Promise<void>;
  canRetry: boolean;
}

const OUTSIDE_TAURI_HINT =
  'Native bridge unavailable. Run `pnpm tauri:dev`; plain browser preview has no IPC.';

export function useChat(): UseChatResult {
  // 单会话 id：useState 惰性初始化只生成一次，避免渲染期写 ref 触发 react-hooks 规则。
  const [sessionId] = useState(() => `merak-session-${Date.now()}`);
  const [messages, setMessages] = useState<UiMessage[]>([]);
  const [status, setStatus] = useState<ChatStatus>('idle');
  const [error, setError] = useState<string | null>(null);

  // 事件处理器里需要定位"当前流式 assistant 消息"，用 ref 而非 state，避免监听 effect 重建。
  // 注意：ref 只在事件回调/命令（渲染期之外）读写，禁止在组件体直接赋值（react-hooks 规则）。
  const streamingIdRef = useRef<string | null>(null);
  const idSeqRef = useRef(0);

  const nextId = useCallback((role: 'user' | 'assistant'): string => {
    idSeqRef.current += 1;
    return `${role}-${idSeqRef.current}`;
  }, []);

  const finalizeStream = useCallback((updater: (msg: UiMessage) => UiMessage) => {
    const targetId = streamingIdRef.current;
    streamingIdRef.current = null;
    if (targetId) {
      setMessages((prev) => prev.map((m) => (m.id === targetId ? updater(m) : m)));
    }
    setStatus('idle');
  }, []);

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
        // 流式结果不在这里返回；成功/失败由 streamDone/streamError 事件收敛。
        await ipc.sendMessage(sessionId, content);
      } catch (e) {
        // 命令级失败（入参非法、同会话并发流等）：事件可能不会到来，就地收敛错误态。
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

  return { messages, status, error, send, cancel, retry, canRetry };
}
