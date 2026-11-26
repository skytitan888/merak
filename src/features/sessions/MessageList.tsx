// SPDX-License-Identifier: MIT

/**
 * 消息列表（E4S4）。
 *
 * - 无消息时用 E2S5 EmptyState 承载空态；有消息时纵向流式排列，新消息自动滚到最新一条。
 * - 错误消息的重试回调下传给 MessageBubble，保持重试点就在失败处（DESIGN.md error 模式）。
 * - M1S23：滚动到顶触发历史分页（onLoadOlder），前插更早一页并保持视觉位置不跳动。
 */
import { useEffect, useLayoutEffect, useRef } from 'react';

import { EmptyState } from '../../components/ui/EmptyState/EmptyState';
import type { UiMessage } from './useChat';
import { MessageBubble } from './MessageBubble';
import './MessageList.css';

/** 距顶部小于该阈值（px）即视为请求更早历史。 */
const SCROLL_TOP_THRESHOLD = 24;

interface MessageListProps {
  messages: UiMessage[];
  onRetry: () => void;
  /** 是否还有更早的历史页。 */
  hasMoreHistory: boolean;
  /** 正在加载更早一页。 */
  loadingOlder: boolean;
  /** 滚动到顶时触发的分页回调。 */
  onLoadOlder: () => void;
}

export function MessageList({
  messages,
  onRetry,
  hasMoreHistory,
  loadingOlder,
  onLoadOlder,
}: MessageListProps): React.JSX.Element {
  const scrollRef = useRef<HTMLDivElement>(null);
  const bottomRef = useRef<HTMLDivElement>(null);
  // 前插历史时记录加载前的滚动几何，渲染后按高度差还原视觉位置。
  const prependGeometryRef = useRef<{ height: number; top: number } | null>(null);

  // 新内容（含流式 delta）到达后滚到底部；前插历史的那一次渲染让位给位置还原 effect。
  useEffect(() => {
    if (prependGeometryRef.current) {
      return;
    }
    bottomRef.current?.scrollIntoView({ block: 'end' });
  }, [messages]);

  // 前插更早一页后：新 scrollTop = 新内容高度 - 旧内容高度 + 旧 scrollTop。
  useLayoutEffect(() => {
    const geometry = prependGeometryRef.current;
    const container = scrollRef.current;
    if (!geometry || !container) {
      return;
    }
    container.scrollTop = container.scrollHeight - geometry.height + geometry.top;
    prependGeometryRef.current = null;
  }, [messages]);

  const handleScroll = (): void => {
    const container = scrollRef.current;
    if (!container || !hasMoreHistory || loadingOlder) {
      return;
    }
    if (container.scrollTop <= SCROLL_TOP_THRESHOLD) {
      prependGeometryRef.current = {
        height: container.scrollHeight,
        top: container.scrollTop,
      };
      onLoadOlder();
    }
  };

  if (messages.length === 0) {
    return (
      <div className="mk-message-list mk-message-list--empty">
        <EmptyState
          title="开始新对话"
          description="发送一条消息即可看到流式响应。M0 阶段由本地 MockProvider 驱动。"
        />
      </div>
    );
  }

  return (
    <div
      ref={scrollRef}
      className="mk-message-list"
      role="log"
      aria-live="polite"
      aria-label="对话消息列表"
      onScroll={handleScroll}
    >
      {hasMoreHistory ? (
        <div className="mk-message-list__load-older" aria-live="off">
          {loadingOlder ? (
            <span className="mk-message-list__load-hint" aria-busy="true">
              正在加载更早消息…
            </span>
          ) : (
            <button
              type="button"
              className="mk-message-list__load-button"
              onClick={() => {
                const container = scrollRef.current;
                if (!container) {
                  onLoadOlder();
                  return;
                }
                prependGeometryRef.current = {
                  height: container.scrollHeight,
                  top: container.scrollTop,
                };
                onLoadOlder();
              }}
            >
              加载更早消息
            </button>
          )}
        </div>
      ) : null}
      {messages.map((message) => (
        <MessageBubble key={message.id} message={message} onRetry={onRetry} />
      ))}
      <div ref={bottomRef} />
    </div>
  );
}
