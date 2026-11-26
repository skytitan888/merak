// SPDX-License-Identifier: MIT

import { afterEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen } from '@testing-library/react';

import { VirtualList } from './VirtualList';

interface Row {
  id: string;
  label: string;
}

function makeItems(count: number): Row[] {
  return Array.from({ length: count }, (_, index) => ({
    id: `row-${index}`,
    label: `第 ${index} 行`,
  }));
}

describe('VirtualList（定高虚拟滚动）', () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });

  it('只渲染视口+overscan 窗口内的行，并用总高占位撑出真实滚动条', () => {
    // jsdom clientHeight 恒 0，显式 mock 视口高度 200（5 行可见）；ResizeObserver 在 jsdom 缺失，组件安全降级。
    vi.spyOn(HTMLElement.prototype, 'clientHeight', 'get').mockReturnValue(200);

    const items = makeItems(100);
    render(
      <VirtualList
        items={items}
        itemHeight={40}
        overscan={4}
        getItemKey={(row) => row.id}
        renderItem={(row) => <span>{row.label}</span>}
        ariaLabel="长列表"
      />
    );

    const list = screen.getByRole('list', { name: '长列表' });
    expect(list).toBeInTheDocument();

    // 起始窗口：start=0，visibleCount=5，end=0+5+4=9 → 渲染 9 行。
    expect(screen.getAllByRole('listitem')).toHaveLength(9);
    expect(screen.getByText('第 0 行')).toBeInTheDocument();
    expect(screen.getByText('第 8 行')).toBeInTheDocument();
    expect(screen.queryByText('第 9 行')).toBeNull();

    // 占位总高 = 100 * 40 = 4000px，保证滚动条比例与真实列表一致。
    const spacer = list.querySelector<HTMLElement>('.mk-virtual-list__spacer')!;
    expect(spacer.style.height).toBe('4000px');
  });

  it('滚动后窗口平移，卸载窗外行并渲染新进入窗口的行', () => {
    vi.spyOn(HTMLElement.prototype, 'clientHeight', 'get').mockReturnValue(200);

    const items = makeItems(100);
    render(
      <VirtualList
        items={items}
        itemHeight={40}
        overscan={4}
        getItemKey={(row) => row.id}
        renderItem={(row) => <span>{row.label}</span>}
      />
    );

    const list = screen.getByRole('list');
    // scrollTop=400 → firstVisible=10，start=6，end=10+5+4=19 → 渲染索引 6..18 共 13 行。
    fireEvent.scroll(list, { target: { scrollTop: 400 } });

    expect(screen.getAllByRole('listitem')).toHaveLength(13);
    expect(screen.queryByText('第 0 行')).toBeNull();
    expect(screen.getByText('第 6 行')).toBeInTheDocument();
    expect(screen.getByText('第 18 行')).toBeInTheDocument();
    expect(screen.queryByText('第 19 行')).toBeNull();

    // 渲染区偏移与 startIndex 对齐：6 * 40 = 240px。
    const windowEl = list.querySelector<HTMLElement>('.mk-virtual-list__window')!;
    expect(windowEl.style.transform).toBe('translateY(240px)');
  });

  it('空列表渲染零行且占位高度为 0', () => {
    vi.spyOn(HTMLElement.prototype, 'clientHeight', 'get').mockReturnValue(200);

    render(
      <VirtualList<Row>
        items={[]}
        itemHeight={40}
        getItemKey={(row) => row.id}
        renderItem={(row) => <span>{row.id}</span>}
      />
    );

    expect(screen.queryAllByRole('listitem')).toHaveLength(0);
    const spacer = screen.getByRole('list').querySelector<HTMLElement>('.mk-virtual-list__spacer')!;
    expect(spacer.style.height).toBe('0px');
  });
});
