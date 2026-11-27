// SPDX-License-Identifier: MIT

/**
 * 对话输入区（E4S4）。
 *
 * - Enter 发送、Shift+Enter 换行（textarea 自动高度，最小/最大行数约束在 CSS）。
 * - 流式中主按钮切换为停止（danger），点击触发 cancel；发送中禁用输入。
 * - 纯受控组件，状态与命令都在 useChat，组件只负责交互与可访问性（label/aria 标注）。
 */
import { useRef, useState, type KeyboardEvent } from 'react';

import { Button } from '../../components/ui/Button/Button';
import { useI18n } from '../../lib/i18n';
import type { ChatStatus } from './useChat';
import './ChatComposer.css';

interface ChatComposerProps {
  status: ChatStatus;
  onSend: (content: string) => void;
  onCancel: () => void;
}

export function ChatComposer({ status, onSend, onCancel }: ChatComposerProps): React.JSX.Element {
  const { t } = useI18n();
  const [value, setValue] = useState('');
  const textareaRef = useRef<HTMLTextAreaElement>(null);
  const streaming = status === 'streaming';
  const trimmed = value.trim();

  const submit = (): void => {
    if (!trimmed || streaming) {
      return;
    }
    onSend(value);
    setValue('');
    // 高度复位，等下一次输入时重新撑开。
    if (textareaRef.current) {
      textareaRef.current.style.height = 'auto';
    }
  };

  const handleKeyDown = (event: KeyboardEvent<HTMLTextAreaElement>): void => {
    // IME 组合期间（中文输入）Enter 只确认候选词，不发送。
    if (event.nativeEvent.isComposing) {
      return;
    }
    if (event.key === 'Enter' && !event.shiftKey) {
      event.preventDefault();
      submit();
    }
  };

  const autoGrow = (element: HTMLTextAreaElement): void => {
    element.style.height = 'auto';
    element.style.height = `${Math.min(element.scrollHeight, 200)}px`;
  };

  return (
    <div className="mk-composer">
      <label className="mk-composer__label" htmlFor="merak-chat-input">
        {t('sessions.composer.label')}
      </label>
      <div className="mk-composer__row">
        <textarea
          ref={textareaRef}
          id="merak-chat-input"
          className="mk-composer__input"
          value={value}
          placeholder={t('sessions.composer.hint')}
          rows={1}
          disabled={streaming}
          aria-label={t('sessions.composer.ariaLabel')}
          onChange={(event) => {
            setValue(event.target.value);
            autoGrow(event.target);
          }}
          onKeyDown={handleKeyDown}
        />
        {streaming ? (
          <Button
            variant="danger"
            onClick={onCancel}
            aria-label={t('sessions.composer.stopAriaLabel')}
          >
            {t('sessions.composer.stop')}
          </Button>
        ) : (
          <Button variant="primary" onClick={submit} disabled={trimmed.length === 0}>
            {t('sessions.composer.send')}
          </Button>
        )}
      </div>
    </div>
  );
}
