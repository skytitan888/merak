// SPDX-License-Identifier: MIT

import { act, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ReactNode } from 'react';

import { I18nProvider } from '../../lib/i18n';
import { isStuckToBottom, MessageList } from './MessageList';
import type { UiMessage } from './useChat';

function renderWithI18n(ui: ReactNode) {
  return render(<I18nProvider>{ui}</I18nProvider>);
}

function uiMessage(id: string, role: 'user' | 'assistant' = 'user'): UiMessage {
  return { id, role, content: `内容 ${id}`, status: 'done' };
}

const baseProps = {
  onRetry: vi.fn(),
  hasMoreHistory: false,
  loadingOlder: false,
  onLoadOlder: vi.fn(),
};

describe('isStuckToBottom（M1S4 贴底判定纯函数）', () => {
  it('距底在阈值内视为贴底', () => {
    expect(isStuckToBottom({ scrollHeight: 1000, scrollTop: 900, clientHeight: 60 })).toBe(true); // distance = 1000-900-60 = 40 <= 48
    expect(isStuckToBottom({ scrollHeight: 1000, scrollTop: 892, clientHeight: 60 })).toBe(true); // distance = 48 恰好等于阈值
  });

  it('用户上翻超过阈值即不贴底，新消息不应强制拉回', () => {
    expect(isStuckToBottom({ scrollHeight: 1000, scrollTop: 800, clientHeight: 60 })).toBe(false); // distance = 140 > 48
  });

  it('jsdom 零几何恒为贴底（默认跟随最新消息）', () => {
    expect(isStuckToBottom({ scrollHeight: 0, scrollTop: 0, clientHeight: 0 })).toBe(true);
  });
});

describe('MessageList 组件', () => {
  let scrollIntoViewMock: ReturnType<typeof vi.fn>;

  beforeEach(() => {
    vi.clearAllMocks();
    // jsdom 的 Element 没有可被 spyOn 替换的 scrollIntoView 自有属性，先显式定义。
    scrollIntoViewMock = vi.fn();
    Object.defineProperty(Element.prototype, 'scrollIntoView', {
      configurable: true,
      writable: true,
      value: scrollIntoViewMock,
    });
  });

  afterEach(() => {
    // 删除测试注入的属性，避免污染其它测试文件。
    delete (Element.prototype as Partial<Element>).scrollIntoView;
  });

  it('无消息时渲染空态而非消息列表', () => {
    renderWithI18n(<MessageList {...baseProps} messages={[]} />);
    expect(screen.getByText('Start a new conversation')).toBeTruthy();
    expect(screen.queryByRole('log')).toBeNull();
  });

  it('resetKey 变化时重置贴底并回到底部（切换会话不沿用上翻位置）', async () => {
    const messages = [uiMessage('m1'), uiMessage('m2')];
    const { rerender } = renderWithI18n(
      <MessageList {...baseProps} messages={messages} resetKey="s1" />
    );
    scrollIntoViewMock.mockClear();

    rerender(
      <I18nProvider>
        <MessageList {...baseProps} messages={messages} resetKey="s2" />
      </I18nProvider>
    );
    await act(async () => {
      await Promise.resolve();
    });
    expect(scrollIntoViewMock).toHaveBeenCalled();
  });

  it('有更早历史时提供「加载更早消息」按钮并触发 onLoadOlder', () => {
    const onLoadOlder = vi.fn();
    renderWithI18n(
      <MessageList
        {...baseProps}
        messages={[uiMessage('m1')]}
        hasMoreHistory={true}
        onLoadOlder={onLoadOlder}
      />
    );
    const button = screen.getByRole('button', { name: 'Load earlier messages' });
    act(() => {
      fireEvent.click(button);
    });
    expect(onLoadOlder).toHaveBeenCalledTimes(1);
  });

  it('加载中按钮让位给忙碌提示，避免重复触发', () => {
    renderWithI18n(
      <MessageList
        {...baseProps}
        messages={[uiMessage('m1')]}
        hasMoreHistory={true}
        loadingOlder={true}
      />
    );
    expect(screen.queryByRole('button', { name: 'Load earlier messages' })).toBeNull();
    expect(screen.getByText('Loading earlier messages…')).toBeTruthy();
  });
});
