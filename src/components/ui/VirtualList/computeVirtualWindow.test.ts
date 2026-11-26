// SPDX-License-Identifier: MIT

import { describe, expect, it } from 'vitest';

import { computeVirtualWindow } from './computeVirtualWindow';

describe('computeVirtualWindow（定高虚拟窗口计算）', () => {
  it('空列表或非法行高返回零窗口但保留总高 0', () => {
    expect(
      computeVirtualWindow({
        scrollTop: 0,
        viewportHeight: 400,
        itemCount: 0,
        itemHeight: 40,
        overscan: 4,
      })
    ).toEqual({ startIndex: 0, endIndex: 0, offsetY: 0, totalHeight: 0 });

    expect(
      computeVirtualWindow({
        scrollTop: 100,
        viewportHeight: 400,
        itemCount: 10,
        itemHeight: 0,
        overscan: 4,
      })
    ).toEqual({ startIndex: 0, endIndex: 0, offsetY: 0, totalHeight: 0 });
  });

  it('起始位置在 overscan 内时 startIndex 钳到 0，并按视口+overscan 计算 endIndex', () => {
    // viewportHeight=200, itemHeight=40 → 可见 5 行；overscan=4 → end = 0+5+4 = 9。
    const window = computeVirtualWindow({
      scrollTop: 0,
      viewportHeight: 200,
      itemCount: 100,
      itemHeight: 40,
      overscan: 4,
    });
    expect(window.startIndex).toBe(0);
    expect(window.endIndex).toBe(9);
    expect(window.offsetY).toBe(0);
    expect(window.totalHeight).toBe(4000);
  });

  it('滚动后窗口随 scrollTop 平移且 offsetY 与 startIndex 对齐', () => {
    // scrollTop=400 → firstVisible=10；start=10-4=6，visibleCount=5，end=10+5+4=19。
    const window = computeVirtualWindow({
      scrollTop: 400,
      viewportHeight: 200,
      itemCount: 100,
      itemHeight: 40,
      overscan: 4,
    });
    expect(window.startIndex).toBe(6);
    expect(window.endIndex).toBe(19);
    expect(window.offsetY).toBe(240);
  });

  it('endIndex 不超过 itemCount（尾部 clamp）', () => {
    const window = computeVirtualWindow({
      scrollTop: 960,
      viewportHeight: 200,
      itemCount: 30,
      itemHeight: 40,
      overscan: 4,
    });
    // firstVisible=24；start=20，end=min(30, 24+5+4=33)=30。
    expect(window.startIndex).toBe(20);
    expect(window.endIndex).toBe(30);
    expect(window.offsetY).toBe(800);
    expect(window.totalHeight).toBe(1200);
  });

  it('数据量小于一个渲染窗口时一次性包含全部行', () => {
    const window = computeVirtualWindow({
      scrollTop: 0,
      viewportHeight: 600,
      itemCount: 3,
      itemHeight: 40,
      overscan: 4,
    });
    expect(window.startIndex).toBe(0);
    expect(window.endIndex).toBe(3);
    expect(window.totalHeight).toBe(120);
  });
});
