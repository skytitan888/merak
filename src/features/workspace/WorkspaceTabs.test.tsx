// SPDX-License-Identifier: MIT

import { act, fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import type { ReactNode } from 'react';

import { I18nProvider } from '../../lib/i18n';
import { WorkspaceTabs } from './WorkspaceTabs';

function renderWithI18n(ui: ReactNode) {
  return render(<I18nProvider>{ui}</I18nProvider>);
}

/** 可计数的时间线替身：挂载次数反映「非活跃 tab 不渲染」。 */
function makeTimelineProbe(mountCount: { value: number }): React.ReactNode {
  function Probe(): React.JSX.Element {
    // 渲染期自增：每次挂载/重渲染都会体现，卸载后再切回应重新挂载。
    mountCount.value += 1;
    return <div data-testid="timeline-probe">时间线内容</div>;
  }
  return <Probe />;
}

function getTab(name: string): HTMLElement {
  return screen.getByRole('tab', { name });
}

describe('WorkspaceTabs（WAI-ARIA Tabs + 非活跃不挂载）', () => {
  it('渲染四个标签，默认激活时间线并暴露完整 tab 语义', () => {
    const mountCount = { value: 0 };
    renderWithI18n(<WorkspaceTabs timeline={makeTimelineProbe(mountCount)} />);

    const tablist = screen.getByRole('tablist', { name: 'Main work area view switcher' });
    expect(tablist).toBeInTheDocument();
    const tabs = screen.getAllByRole('tab');
    expect(tabs.map((tab) => tab.textContent)).toEqual([
      'Timeline',
      'Screen live',
      'Diff',
      'Artifacts',
    ]);

    const timelineTab = getTab('Timeline');
    expect(timelineTab).toHaveAttribute('aria-selected', 'true');
    expect(timelineTab).toHaveAttribute('tabindex', '0');
    // 其余 tab roving tabindex 为 -1，只有活跃 tab 在 Tab 序。
    expect(getTab('Screen live')).toHaveAttribute('tabindex', '-1');

    // 默认挂载时间线内容，存在对应 tabpanel。
    expect(screen.getByRole('tabpanel')).toBeInTheDocument();
    expect(screen.getByTestId('timeline-probe')).toBeInTheDocument();
    expect(mountCount.value).toBeGreaterThan(0);
  });

  it('切换到 diff 标签后时间线卸载、切回重新挂载，未传 diff 时走回退空态', () => {
    const mountCount = { value: 0 };
    renderWithI18n(<WorkspaceTabs timeline={makeTimelineProbe(mountCount)} />);
    const beforeUnmount = mountCount.value;

    act(() => {
      getTab('Diff').click();
    });

    // 时间线内容不挂载（非活跃 tab 不占渲染/副作用）。
    expect(screen.queryByTestId('timeline-probe')).not.toBeInTheDocument();
    const diffTab = getTab('Diff');
    expect(diffTab).toHaveAttribute('aria-selected', 'true');
    expect(diffTab).toHaveAttribute('tabindex', '0');
    expect(getTab('Timeline')).toHaveAttribute('tabindex', '-1');
    // M1S12 后 diff 无内容时显示回退空态（不再是 Coming soon 占位）。
    expect(
      screen.getByText('No checkpoint view is available for the current session yet.')
    ).toBeInTheDocument();
    // tabpanel 的 aria-labelledby 指向活跃 tab。
    expect(screen.getByRole('tabpanel')).toHaveAttribute('aria-labelledby', diffTab.id);

    act(() => {
      getTab('Timeline').click();
    });
    expect(screen.getByTestId('timeline-probe')).toBeInTheDocument();
    // 重新挂载后计数应继续增长。
    expect(mountCount.value).toBeGreaterThan(beforeUnmount);
  });

  it('传入 diff 内容时 Diff 标签渲染真实节点且不挂载时间线', () => {
    renderWithI18n(
      <WorkspaceTabs
        timeline={<div data-testid="timeline-probe" />}
        diff={<div data-testid="diff-probe">检查点视图</div>}
      />
    );

    act(() => {
      getTab('Diff').click();
    });
    expect(screen.getByTestId('diff-probe')).toBeInTheDocument();
    expect(screen.queryByTestId('timeline-probe')).not.toBeInTheDocument();
    expect(
      screen.queryByText('No checkpoint view is available for the current session yet.')
    ).not.toBeInTheDocument();
  });

  it('方向键与 Home/End 在标签间循环移动焦点并切换激活态', () => {
    renderWithI18n(<WorkspaceTabs timeline={<div />} />);
    const timeline = getTab('Timeline');
    const screenTab = getTab('Screen live');
    const diff = getTab('Diff');
    const artifact = getTab('Artifacts');

    act(() => {
      timeline.focus();
    });
    // Right 前进。
    act(() => {
      fireEvent.keyDown(timeline, { key: 'ArrowRight' });
    });
    expect(document.activeElement).toBe(screenTab);
    expect(screenTab).toHaveAttribute('aria-selected', 'true');

    // End 跳末位。
    act(() => {
      fireEvent.keyDown(screenTab, { key: 'End' });
    });
    expect(document.activeElement).toBe(artifact);

    // 末位 Right 循环回首。
    act(() => {
      fireEvent.keyDown(artifact, { key: 'ArrowRight' });
    });
    expect(document.activeElement).toBe(timeline);

    // Home 回首，Left 从首循环到末。
    act(() => {
      fireEvent.keyDown(timeline, { key: 'Home' });
    });
    act(() => {
      fireEvent.keyDown(timeline, { key: 'ArrowLeft' });
    });
    expect(document.activeElement).toBe(artifact);
    // 无关键不处理。
    act(() => {
      fireEvent.keyDown(artifact, { key: 'Enter' });
    });
    expect(document.activeElement).toBe(artifact);
    expect(diff).toHaveAttribute('aria-selected', 'false');
  });

  it('defaultActive 可指定初始标签', () => {
    renderWithI18n(<WorkspaceTabs timeline={<div />} defaultActive="artifact" />);
    expect(getTab('Artifacts')).toHaveAttribute('aria-selected', 'true');
    expect(screen.getByText('Task artifacts · Coming soon')).toBeInTheDocument();
    expect(screen.queryByRole('tablist')).toBeInTheDocument();
  });
});
