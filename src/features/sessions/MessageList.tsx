/**
 * 消息列表（E4S4）。
 *
 * - 无消息时用 E2S5 EmptyState 承载空态；有消息时纵向流式排列，自动滚到最新一条。
 * - 错误消息的重试回调下传给 MessageBubble，保持重试点就在失败处（DESIGN.md error 模式）。
 */
import { useEffect, useRef } from 'react';

import { EmptyState } from '../../components/ui/EmptyState/EmptyState';
import type { UiMessage } from './useChat';
import { MessageBubble } from './MessageBubble';
import './MessageList.css';

interface MessageListProps {
  messages: UiMessage[];
  onRetry: () => void;
}

export function MessageList({ messages, onRetry }: MessageListProps): React.JSX.Element {
  const bottomRef = useRef<HTMLDivElement>(null);

  // 新内容（含流式 delta）到达后滚到底部；自动滚动只在内容变化时触发，不劫持用户滚动条之外的行为。
  useEffect(() => {
    bottomRef.current?.scrollIntoView({ block: 'end' });
  }, [messages]);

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
    <div className="mk-message-list" role="log" aria-live="polite" aria-label="对话消息列表">
      {messages.map((message) => (
        <MessageBubble key={message.id} message={message} onRetry={onRetry} />
      ))}
      <div ref={bottomRef} />
    </div>
  );
}
