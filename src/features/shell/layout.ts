// SPDX-License-Identifier: MIT

/**
 * AppShell 布局常量与 token 读取（E2S2）。
 *
 * 断点字面量在 tokens.css（--breakpoint-*）、AppShell.css（@media 无法消费自定义属性）与本文件
 * 三处保持同一数值：改断点时三处同步，并同步 ADR-0017。
 * 宽度钳制区间不在 JS 写死：运行时经 getComputedStyle 读取 design token，token 缺失才回退常量。
 */

export const BREAKPOINT_NARROW = 860;
export const BREAKPOINT_WIDE = 1200;

export type ShellTier = 'narrow' | 'medium' | 'wide';

/** 仅作 token 读取失败时的兜底，正常路径不使用（与 tokens.css 同值）。 */
const FALLBACK = {
  panelMin: 280,
  sidebarDefault: 320,
  sidebarMax: 460,
} as const;

function readPxToken(name: string, fallback: number): number {
  if (typeof window === 'undefined') return fallback;
  const raw = window.getComputedStyle(document.documentElement).getPropertyValue(name).trim();
  const parsed = Number.parseFloat(raw);
  return Number.isFinite(parsed) && parsed > 0 ? parsed : fallback;
}

/** 读取一次当前生效的侧栏宽度 token（拖拽开始时调用，避免每次 pointermove 强制布局）。 */
export function readShellWidthTokens(): { min: number; default: number; max: number } {
  return {
    min: readPxToken('--panel-min-width', FALLBACK.panelMin),
    default: readPxToken('--sidebar-width-default', FALLBACK.sidebarDefault),
    max: readPxToken('--sidebar-width-max', FALLBACK.sidebarMax),
  };
}

export function tierFromWidth(width: number): ShellTier {
  if (width >= BREAKPOINT_WIDE) return 'wide';
  if (width >= BREAKPOINT_NARROW) return 'medium';
  return 'narrow';
}

/** localStorage 键；WebView 禁用存储时各 hook 静默降级为内存态。 */
export const STORAGE_KEYS = {
  navCollapsed: 'merak.shell.navCollapsed',
  sidebarWidth: 'merak.shell.sidebarWidth',
} as const;
