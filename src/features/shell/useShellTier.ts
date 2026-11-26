// SPDX-License-Identifier: MIT

import { useEffect, useRef, useState } from 'react';

import { BREAKPOINT_NARROW, BREAKPOINT_WIDE, tierFromWidth, type ShellTier } from './layout';

/**
 * 三档断点的窗口宽度监听（E2S2）。
 *
 * 用 window.innerWidth 单一数据源（不并发两个 matchMedia 监听），resize 经 rAF 合帧。
 * 初始值用 matchMedia 判定以避免首帧错档；SSR/无 window 环境退化为 wide（本项目是 Tauri WebView，
 * 该分支只为测试与类型完整）。
 *
 * onTierChange 仅在档位实际变化时、于 resize 事件回调内调用——调用方在这里 setState 属于
 * "订阅外部系统、在回调里写状态"，不触发 react-hooks/set-state-in-effect。
 */
export function useShellTier(onTierChange?: (tier: ShellTier) => void): ShellTier {
  const [tier, setTier] = useState<ShellTier>(() => {
    if (typeof window === 'undefined') return 'wide';
    if (window.matchMedia(`(min-width: ${BREAKPOINT_WIDE}px)`).matches) return 'wide';
    if (window.matchMedia(`(min-width: ${BREAKPOINT_NARROW}px)`).matches) return 'medium';
    return 'narrow';
  });

  const onTierChangeRef = useRef(onTierChange);
  useEffect(() => {
    onTierChangeRef.current = onTierChange;
  }, [onTierChange]);

  useEffect(() => {
    let frame = 0;
    const onResize = (): void => {
      if (frame !== 0) return;
      frame = window.requestAnimationFrame(() => {
        frame = 0;
        setTier((prev) => {
          const next = tierFromWidth(window.innerWidth);
          if (next !== prev) onTierChangeRef.current?.(next);
          return next;
        });
      });
    };
    window.addEventListener('resize', onResize);
    return () => {
      window.removeEventListener('resize', onResize);
      if (frame !== 0) window.cancelAnimationFrame(frame);
    };
  }, []);

  return tier;
}
