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
import { useI18n } from '../../lib/i18n';
import type { UiMessage } from './useChat';
import { MessageBubble } from './MessageBubble';
import './MessageList.css';

/** 距顶部小于该阈值（px）即视为请求更早历史。 */
const SCROLL_TOP_THRESHOLD = 24;
/** 距底部小于该阈值（px）即视为仍贴底，新消息允许自动滚底（M1S4 兑现 ADR-0010 边界）。 */
export const SCROLL_BOTTOM_THRESHOLD = 48;

/**
 * 纯函数：依据容器滚动几何判断是否仍贴底。抽离组件以便单测（jsdom 不做真实布局）。
 * 贴底时新消息自动滚底；用户上翻使距离超过阈值后返回 false，不再强制拉回。
 */
export function isStuckToBottom(geometry: {
  scrollHeight: number;
  scrollTop: number;
  clientHeight: number;
}): boolean {
  const distanceToBottom = geometry.scrollHeight - geometry.scrollTop - geometry.clientHeight;
  return distanceToBottom <= SCROLL_BOTTOM_THRESHOLD;
}

interface MessageListProps {
  messages: UiMessage[];
  onRetry: () => void;
  /** 是否还有更早的历史页。 */
  hasMoreHistory: boolean;
  /** 正在加载更早一页。 */
  loadingOlder: boolean;
  /** 滚动到顶时触发的分页回调。 */
  onLoadOlder: () => void;
  /** 会话标识：切换即重置贴底状态并回到底部，避免沿用上一个会话的上翻位置。 */
  resetKey?: string;
}

export function MessageList({
  messages,
  onRetry,
  hasMoreHistory,
  loadingOlder,
  onLoadOlder,
  resetKey,
}: MessageListProps): React.JSX.Element {
  const { t } = useI18n();
  const scrollRef = useRef<HTMLDivElement>(null);
  const bottomRef = useRef<HTMLDivElement>(null);
  // 前插历史时记录加载前的滚动几何，渲染后按高度差还原视觉位置。
  const prependGeometryRef = useRef<{ height: number; top: number } | null>(null);
  // 是否仍贴底：贴底时新消息（含流式 delta）自动滚底；用户上翻后置 false，不强制拉回（ADR-0010）。
  const stickToBottomRef = useRef(true);

  // 新内容（含流式 delta）到达后，仅在贴底时滚到底；前插历史的渲染让位给位置还原 effect。
  useEffect(() => {
    if (prependGeometryRef.current) {
      return;
    }
    if (stickToBottomRef.current) {
      bottomRef.current?.scrollIntoView({ block: 'end' });
    }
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

  // 切换会话：重置贴底标记并回到底部，新会话默认跟随最新消息（不沿用上翻位置）。
  useEffect(() => {
    stickToBottomRef.current = true;
    bottomRef.current?.scrollIntoView({ block: 'end' });
  }, [resetKey]);

  const handleScroll = (): void => {
    const container = scrollRef.current;
    if (!container) {
      return;
    }
    // 依据与底部的距离更新贴底标记：用户上翻读历史时不再被新消息强制拉回，
    // 滚回底部附近则恢复自动跟随（流式输出继续滚底）。
    const distanceToBottom = container.scrollHeight - container.scrollTop - container.clientHeight;
    stickToBottomRef.current = distanceToBottom <= SCROLL_BOTTOM_THRESHOLD;

    if (!hasMoreHistory || loadingOlder) {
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
          title={t('sessions.startConversation')}
          description={t('sessions.startConversationDesc')}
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
      aria-label={t('sessions.messageListAria')}
      onScroll={handleScroll}
    >
      {hasMoreHistory ? (
        <div className="mk-message-list__load-older" aria-live="off">
          {loadingOlder ? (
            <span className="mk-message-list__load-hint" aria-busy="true">
              {t('sessions.loadingOlder')}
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
              {t('sessions.loadOlder')}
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
