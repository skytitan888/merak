// SPDX-License-Identifier: MIT

/**
 * 看板时间格式化纯函数（M2S10）。
 *
 * 后端时间戳是 epoch 毫秒（Rust u64 经 f64/number 过 IPC，见 ADR-0071），这里只做
 * locale 感知的本地化展示，不回写、不参与状态机。固定 24 小时制以匹配审计/timeline
 * 既有约定（hour12:false），locale 直接取当前 i18n locale，避免硬编码 'zh-CN'。
 */
import type { Locale } from '../../lib/i18n';

/**
 * @param ts     epoch 毫秒；null 表示该 run 尚未产生更新时间。
 * @param locale 当前 i18n locale（en | zh-CN）。
 * @returns 本地化时间字符串；ts 为 null 返回空串，由调用方决定占位文案。
 */
export function formatBoardTime(ts: number | null, locale: Locale): string {
  if (ts === null || Number.isNaN(ts)) return '';
  return new Date(ts).toLocaleString(locale, { hour12: false });
}
