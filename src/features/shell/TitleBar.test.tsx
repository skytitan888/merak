// SPDX-License-Identifier: MIT

import { act, fireEvent, render, screen } from '@testing-library/react';
import type { ReactNode } from 'react';
import { describe, expect, it, vi } from 'vitest';

import { TitleBar } from './TitleBar';
import { createNoopWindowControls } from './windowControls';
import { I18nProvider } from '../../lib/i18n';

// M1S6：TitleBar 文案走 i18n，测试在 Provider 内渲染（默认英文 locale）。
function renderWithI18n(ui: ReactNode): ReturnType<typeof render> {
  return render(<I18nProvider>{ui}</I18nProvider>);
}

describe('TitleBar', () => {
  it('渲染标题与三个窗口控制按钮，并带拖拽标记', () => {
    const controls = createNoopWindowControls();
    renderWithI18n(<TitleBar controls={controls} />);

    expect(screen.getByText('Merak')).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Minimize' })).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Maximize or restore' })).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Close to tray' })).toBeTruthy();

    const header = screen.getByRole('group', { name: 'Window controls' }).closest('header');
    // React 把布尔 data-* 序列化为 "true"；Tauri 按属性存在性识别拖拽区，断言存在即可。
    expect(header?.hasAttribute('data-tauri-drag-region')).toBe(true);
  });

  it('点击按钮分发到注入的 WindowControls', async () => {
    const controls = createNoopWindowControls();
    renderWithI18n(<TitleBar controls={controls} />);

    // 每次点击后等微任务落定，让 busy 复位（真实用户在按钮 disabled 期间无法连点）。
    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: 'Minimize' }));
      await Promise.resolve();
    });
    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: 'Maximize or restore' }));
      await Promise.resolve();
    });
    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: 'Close to tray' }));
      await Promise.resolve();
    });

    expect(controls.calls).toEqual(['minimize', 'toggleMaximize', 'close']);
  });

  it('动作进行中禁用全部按钮，结束后恢复', async () => {
    let resolveAction: () => void = () => undefined;
    const inFlight = new Promise<void>((resolve) => {
      resolveAction = resolve;
    });
    const controls = {
      minimize: vi.fn(() => inFlight),
      toggleMaximize: vi.fn(),
      close: vi.fn(),
    };
    renderWithI18n(<TitleBar controls={controls} />);

    const minimizeBtn = screen.getByRole('button', { name: 'Minimize' });
    const closeBtn = screen.getByRole('button', { name: 'Close to tray' });
    act(() => {
      fireEvent.click(minimizeBtn);
    });

    // Promise 未决期间三按钮全禁用，避免并发窗口操作。
    expect((minimizeBtn as HTMLButtonElement).disabled).toBe(true);
    expect((closeBtn as HTMLButtonElement).disabled).toBe(true);

    await act(async () => {
      resolveAction();
      await inFlight;
    });

    expect((minimizeBtn as HTMLButtonElement).disabled).toBe(false);
  });

  it('支持自定义标题', () => {
    renderWithI18n(<TitleBar title="Merak — 会话" controls={createNoopWindowControls()} />);
    expect(screen.getByText('Merak — 会话')).toBeTruthy();
  });
});
