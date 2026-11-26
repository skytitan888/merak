// SPDX-License-Identifier: MIT

// M1S13：通用焦点陷阱。打开期间把 Tab/Shift+Tab 循环限制在容器内，关闭时还原触发元素焦点。
// 从 ApprovalDialog 的局部实现上移为通用 hook，供 Modal 内置使用；容器由调用方以 ref 提供，
// 不再依赖 document.querySelector，避免多弹层时选错节点。
import { useEffect, type RefObject } from 'react';

/** 可被 Tab 聚焦的元素选择器（与 WAI-ARIA dialog 模态实践对齐）。 */
export const FOCUSABLE_SELECTOR =
  'button:not([disabled]), [href], input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])';

/** 收集容器内当前可见的可聚焦元素（hidden/aria-hidden 子树排除）。 */
export function getFocusableElements(container: HTMLElement): HTMLElement[] {
  return Array.from(container.querySelectorAll<HTMLElement>(FOCUSABLE_SELECTOR)).filter(
    (element) => !element.hasAttribute('hidden') && element.closest('[aria-hidden="true"]') === null
  );
}

/**
 * @param active 是否启用陷阱（通常等于弹窗 open）。
 * @param containerRef 陷阱边界元素（Modal panel）。
 */
export function useFocusTrap(active: boolean, containerRef: RefObject<HTMLElement | null>): void {
  useEffect(() => {
    if (!active) return;
    const container = containerRef.current;
    if (!container) return;

    const previouslyFocused =
      document.activeElement instanceof HTMLElement ? document.activeElement : null;

    // 打开即把焦点移入：优先第一个可聚焦元素，容器自身 tabIndex=-1 兜底。
    const initial = getFocusableElements(container);
    if (initial[0]) {
      initial[0].focus();
    } else {
      container.focus();
    }

    const onKeyDown = (event: KeyboardEvent): void => {
      if (event.key !== 'Tab') return;
      const focusables = getFocusableElements(container);
      if (focusables.length === 0) {
        event.preventDefault();
        container.focus();
        return;
      }
      const first = focusables[0]!;
      const last = focusables[focusables.length - 1]!;
      const current = document.activeElement;
      if (event.shiftKey) {
        if (current === first || !container.contains(current)) {
          event.preventDefault();
          last.focus();
        }
      } else if (current === last) {
        event.preventDefault();
        first.focus();
      }
    };

    // 捕获阶段监听，抢在业务 keydown 之前拦截 Tab。
    document.addEventListener('keydown', onKeyDown, true);
    return () => {
      document.removeEventListener('keydown', onKeyDown, true);
      // 关闭后把焦点还给打开弹窗前的元素，保证键盘焦点闭环不丢失。
      previouslyFocused?.focus();
    };
  }, [active, containerRef]);
}
