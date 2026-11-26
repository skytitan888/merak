// SPDX-License-Identifier: MIT

import { render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';

import { Toggle } from './Toggle';

describe('Toggle（ARIA switch）', () => {
  it('关闭态暴露 role=switch 与 aria-checked=false，并透传无障碍名', () => {
    render(<Toggle checked={false} onChange={vi.fn()} ariaLabel="允许数据出境" />);
    const toggle = screen.getByRole('switch', { name: '允许数据出境' });
    expect(toggle).toHaveAttribute('aria-checked', 'false');
  });

  it('点击时以取反值回调，打开态 aria-checked=true', () => {
    const onChange = vi.fn();
    const { rerender } = render(
      <Toggle checked={false} onChange={onChange} ariaLabel="训练开关" />
    );
    const toggle = screen.getByRole('switch', { name: '训练开关' });
    toggle.click();
    expect(onChange).toHaveBeenCalledWith(true);

    rerender(<Toggle checked={true} onChange={onChange} ariaLabel="训练开关" />);
    expect(screen.getByRole('switch', { name: '训练开关' })).toHaveAttribute(
      'aria-checked',
      'true'
    );
  });

  it('禁用态不触发回调且带 disabled', () => {
    const onChange = vi.fn();
    render(<Toggle checked={false} onChange={onChange} ariaLabel="禁用开关" disabled />);
    const toggle = screen.getByRole('switch', { name: '禁用开关' });
    expect(toggle).toBeDisabled();
    toggle.click();
    expect(onChange).not.toHaveBeenCalled();
  });
});
