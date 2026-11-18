/**
 * 对话视图（E4S4）：useChat 状态 + MessageList + ChatComposer 的组装层。
 * 顶层错误（发送失败/非 Tauri 环境）用错误色 callout 呈现，消息级错误仍在气泡内就地展示。
 */
import { ChatComposer } from './ChatComposer';
import { MessageList } from './MessageList';
import { useChat } from './useChat';
import './ChatView.css';

export function ChatView(): React.JSX.Element {
  const { messages, status, error, send, cancel, retry } = useChat();

  return (
    <section className="mk-chat" aria-label="Merak chat">
      <header className="mk-chat__header">
        <div className="mk-chat__header-row">
          <h1 className="mk-chat__title">Merak</h1>
          <a className="mk-chat__nav" href="#/mcp">
            MCP 设置
          </a>
        </div>
        <p className="mk-chat__subtitle">Local-first agent workbench · M0 mock stream</p>
      </header>

      {error ? (
        <div className="mk-chat__error" role="alert">
          {error}
        </div>
      ) : null}

      <div className="mk-chat__body">
        <MessageList messages={messages} onRetry={() => void retry()} />
      </div>

      <footer className="mk-chat__footer">
        <ChatComposer status={status} onSend={(content) => void send(content)} onCancel={cancel} />
      </footer>
    </section>
  );
}
