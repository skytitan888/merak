// SPDX-License-Identifier: MIT

/**
 * 单条消息气泡（E4S4）。
 *
 * - assistant 消息经 MarkdownContent（M1S4 起 react-markdown + remark-gfm 走 lazy 独立 chunk）
 *   渲染基础 Markdown（标题/列表/代码块/引用/表格/删除线）；库默认对原始 HTML 转义，
 *   桌面端不引入 rehype-raw，杜绝内嵌脚本（安全默认，见 ADR-0010 决策 4）。
 * - streaming 时空内容显示光标占位；error 态走 E2S5 ErrorState（role=alert + 错误码诊断）。
 * - 所有颜色/间距/圆角只引用 design token，class 统一 mk- 前缀。
 */
import { ErrorState } from '../../components/ui/ErrorState/ErrorState';
import { useI18n } from '../../lib/i18n';
import { MarkdownContent } from './MarkdownContent';
import type { UiMessage } from './useChat';
import './MessageBubble.css';

interface MessageBubbleProps {
  message: UiMessage;
  onRetry: () => void;
}

export function MessageBubble({ message, onRetry }: MessageBubbleProps): React.JSX.Element {
  const { t } = useI18n();
  const isAssistant = message.role === 'assistant';

  return (
    <article
      className={`mk-message mk-message--${message.role}`}
      aria-label={isAssistant ? t('sessions.roleAria.assistant') : t('sessions.roleAria.user')}
    >
      <div className="mk-message__role">
        {isAssistant ? t('sessions.role.assistant') : t('sessions.role.user')}
      </div>

      {message.status === 'error' ? (
        <ErrorState
          title={t('sessions.responseFailed')}
          message={message.errorMessage ?? t('sessions.responseFailedDesc')}
          {...(message.errorCode ? { diagnostic: message.errorCode } : {})}
          onRetry={onRetry}
          retryLabel={t('common.retry')}
        />
      ) : (
        <div className="mk-message__bubble">
          {message.content === '' && message.status === 'streaming' ? (
            <span className="mk-message__caret" aria-hidden="true" />
          ) : (
            <div className="mk-message__markdown">
              <MarkdownContent content={message.content} />
            </div>
          )}
        </div>
      )}
    </article>
  );
}
