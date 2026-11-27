// SPDX-License-Identifier: MIT

import { afterEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen } from '@testing-library/react';
import type { ReactNode } from 'react';

import { I18nProvider } from '../../../lib/i18n';
import { Modal } from './Modal';

// Modal 内部经 useI18n 取关闭按钮 aria-label，测试须包 I18nProvider（jsdom 下默认英文 locale）。
function renderWithI18n(ui: ReactNode) {
  return render(<I18nProvider>{ui}</I18nProvider>);
}

describe('Modal 内建焦点陷阱（M1S13）', () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });

  it('打开时把焦点移入首个可聚焦元素，Tab/Shift+Tab 在边界循环', () => {
    // jsdom 不实现 Tab 原生焦点遍历，只有显式 .focus() 会改变 activeElement，
    // 因此这里验证陷阱的两个显式 wrap 分支（与 ApprovalDialog 既有测试同策略）。
    renderWithI18n(
      <>
        <button type="button">打开</button>
        <Modal open onClose={() => undefined} title="测试弹窗" footer={<button>确认</button>}>
          <button>次要操作</button>
        </Modal>
      </>
    );

    const dialog = screen.getByRole('dialog');
    const closeButton = screen.getByRole('button', { name: 'Close dialog' });
    const confirm = screen.getByRole('button', { name: '确认' });

    // 打开即聚焦首个可聚焦元素（DOM 序：关闭按钮在 header 最前）。
    expect(document.activeElement).toBe(closeButton);
    expect(dialog).toHaveAttribute('aria-modal', 'true');

    // 焦点在末尾元素按 Tab，捕获阶段拦截并循环回首元素。
    act(() => confirm.focus());
    expect(document.activeElement).toBe(confirm);
    fireEvent.keyDown(document, { key: 'Tab', bubbles: true, cancelable: true });
    expect(document.activeElement).toBe(closeButton);

    // 焦点在首元素按 Shift+Tab，循环到末尾元素。
    act(() => closeButton.focus());
    fireEvent.keyDown(document, { key: 'Tab', shiftKey: true, bubbles: true, cancelable: true });
    expect(document.activeElement).toBe(confirm);
  });

  it('关闭后把焦点还原给打开前的触发元素', () => {
    const { rerender } = renderWithI18n(
      <>
        <button type="button">打开</button>
        <Modal open={false} onClose={() => undefined} title="测试弹窗">
          <p>正文</p>
        </Modal>
      </>
    );

    const trigger = screen.getByRole('button', { name: '打开' });
    // 先让触发元素持有焦点，再打开弹窗：陷阱 effect 在此时记录 previouslyFocused。
    act(() => trigger.focus());
    expect(document.activeElement).toBe(trigger);

    rerender(
      <I18nProvider>
        <button type="button">打开</button>
        <Modal open onClose={() => undefined} title="测试弹窗">
          <p>正文</p>
        </Modal>
      </I18nProvider>
    );

    // 弹窗打开后焦点被陷阱接管到关闭按钮。
    expect(document.activeElement).toBe(screen.getByRole('button', { name: 'Close dialog' }));

    rerender(
      <I18nProvider>
        <button type="button">打开</button>
        <Modal open={false} onClose={() => undefined} title="测试弹窗">
          <p>正文</p>
        </Modal>
      </I18nProvider>
    );

    // 关闭后 cleanup 把焦点还给打开前记录的触发元素。
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(document.activeElement).toBe(trigger);
  });

  it('dismissible=false 时 Esc 不触发 onClose 且关闭按钮禁用', () => {
    const onClose = vi.fn();
    renderWithI18n(
      <Modal open dismissible={false} onClose={onClose} title="硬暂停">
        <p>不可绕过</p>
      </Modal>
    );

    fireEvent.keyDown(document, { key: 'Escape', bubbles: true, cancelable: true });
    expect(onClose).not.toHaveBeenCalled();
    expect(screen.getByRole('button', { name: 'Close dialog' })).toBeDisabled();
  });
});
