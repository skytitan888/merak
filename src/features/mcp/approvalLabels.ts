// SPDX-License-Identifier: MIT

/**
 * 硬暂停动作线值 → 中文展示元数据（M1S11）。
 *
 * 线值与后端 `SensitiveAction::as_str`（core/policy/mod.rs）严格对齐：
 * payment / send_message / delete / commit。未知线值回落展示原值，不伪造语义。
 */
import type { BadgeTone } from '../../components/ui';

const ACTION_LABELS: Record<string, string> = {
  payment: '付款',
  send_message: '发送消息',
  delete: '删除',
  commit: '提交',
};

const ACTION_TONES: Record<string, BadgeTone> = {
  payment: 'danger',
  delete: 'danger',
  commit: 'warning',
  send_message: 'warning',
};

/** 动作线值的中文标签；未登记的线值原样返回（后端新增动作时前端不崩）。 */
export function approvalActionLabel(action: string): string {
  return ACTION_LABELS[action] ?? action;
}

/** 动作对应 Badge 语义色；未登记线值用中性色。 */
export function approvalActionTone(action: string): BadgeTone {
  return ACTION_TONES[action] ?? 'neutral';
}
