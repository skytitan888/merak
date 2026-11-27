// SPDX-License-Identifier: MIT

import { act, fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';

import { TitleBar } from './TitleBar';
import { createNoopWindowControls } from './windowControls';

describe('TitleBar', () => {
  it('渲染标题与三个窗口控制按钮，并带拖拽标记', () => {
    const controls = createNoopWindowControls();
    render(<TitleBar controls={controls} />);

    expect(screen.getByText('Merak')).toBeTruthy();
    expect(screen.getByRole('button', { name: '最小化' })).toBeTruthy();
    expect(screen.getByRole('button', { name: '最大化或还原' })).toBeTruthy();
    expect(screen.getByRole('button', { name: '关闭到托盘' })).toBeTruthy();

    const header = screen.getByRole('group', { name: '窗口控制' }).closest('header');
    // React 把布尔 data-* 序列化为 "true"；Tauri 按属性存在性识别拖拽区，断言存在即可。
    expect(header?.hasAttribute('data-tauri-drag-region')).toBe(true);
  });

  it('点击按钮分发到注入的 WindowControls', async () => {
    const controls = createNoopWindowControls();
    render(<TitleBar controls={controls} />);

    // 每次点击后等微任务落定，让 busy 复位（真实用户在按钮 disabled 期间无法连点）。
    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: '最小化' }));
      await Promise.resolve();
    });
    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: '最大化或还原' }));
      await Promise.resolve();
    });
    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: '关闭到托盘' }));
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
    render(<TitleBar controls={controls} />);

    const minimizeBtn = screen.getByRole('button', { name: '最小化' });
    const closeBtn = screen.getByRole('button', { name: '关闭到托盘' });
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
    render(<TitleBar title="Merak — 会话" controls={createNoopWindowControls()} />);
    expect(screen.getByText('Merak — 会话')).toBeTruthy();
  });
});
