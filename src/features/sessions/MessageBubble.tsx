/**
 * 单条消息气泡（E4S4）。
 *
 * - assistant 消息用 react-markdown + remark-gfm 渲染基础 Markdown（标题/列表/代码块/引用/表格/删除线）；
 *   库默认对原始 HTML 转义，桌面端不引入 rehype-raw，杜绝内嵌脚本（安全默认）。
 * - streaming 时空内容显示光标占位；error 态走 E2S5 ErrorState（role=alert + 错误码诊断）。
 * - 所有颜色/间距/圆角只引用 design token，class 统一 mk- 前缀。
 */
import ReactMarkdown from 'react-markdown';
import remarkGfm from 'remark-gfm';

import { ErrorState } from '../../components/ui/ErrorState/ErrorState';
import type { UiMessage } from './useChat';
import './MessageBubble.css';

interface MessageBubbleProps {
  message: UiMessage;
  onRetry: () => void;
}

export function MessageBubble({ message, onRetry }: MessageBubbleProps): React.JSX.Element {
  const isAssistant = message.role === 'assistant';

  return (
    <article
      className={`mk-message mk-message--${message.role}`}
      aria-label={`${isAssistant ? 'Assistant' : 'You'} message`}
    >
      <div className="mk-message__role">{isAssistant ? 'Merak' : 'You'}</div>

      {message.status === 'error' ? (
        <ErrorState
          title="Response failed"
          message={message.errorMessage ?? 'The model stream ended with an error.'}
          {...(message.errorCode ? { diagnostic: message.errorCode } : {})}
          onRetry={onRetry}
          retryLabel="Retry"
        />
      ) : (
        <div className="mk-message__bubble">
          {message.content === '' && message.status === 'streaming' ? (
            <span className="mk-message__caret" aria-hidden="true" />
          ) : (
            <div className="mk-message__markdown">
              <ReactMarkdown remarkPlugins={[remarkGfm]}>{message.content}</ReactMarkdown>
            </div>
          )}
        </div>
      )}
    </article>
  );
}
