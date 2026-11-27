// SPDX-License-Identifier: MIT

import { render, screen, waitFor } from '@testing-library/react';
import { describe, expect, it } from 'vitest';

import { MarkdownContent } from './MarkdownContent';

describe('MarkdownContent 懒加载边界（M1S4）', () => {
  it('先显示 Suspense 忙碌态，分包解析后渲染真实 Markdown 且转义原始 HTML', async () => {
    const { container } = render(
      <MarkdownContent content={'**加粗**\n\n<img src="x" onerror="alert(1)">'} />
    );

    // 分包加载中的可访问忙碌指示（aria-busy）。
    const fallback = container.querySelector('.mk-message__markdown-loading');
    expect(fallback?.getAttribute('aria-busy')).toBe('true');

    // 动态 import 解析后，remark-gfm 把 **加粗** 渲染成 <strong>。
    await waitFor(() => {
      expect(screen.getByText('加粗')).toBeTruthy();
    });
    const strong = container.querySelector('strong');
    expect(strong?.textContent).toBe('加粗');

    // 不引 rehype-raw：原始 HTML 不被解析成元素，只作文本，无 XSS 面。
    expect(container.querySelector('img')).toBeNull();
    expect(container.textContent).toContain('<img');
  });
});
