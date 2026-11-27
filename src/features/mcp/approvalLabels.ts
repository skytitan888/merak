// SPDX-License-Identifier: MIT

/**
 * 硬暂停动作线值 → 展示元数据（M1S11，i18n 迁移于 M1S6）。
 *
 * 线值与后端 `SensitiveAction::as_str`（core/policy/mod.rs）严格对齐：
 * payment / send_message / delete / commit。未知线值回落展示原值，不伪造语义。
 * 纯函数模块不能调 useI18n：标签表只存 MessageKey，由消费组件 t() 翻译；
 * ACTION_TONES 是 Badge 语义色而非文案，保持不变。
 */
import type { MessageKey } from '../../lib/i18n';
import type { BadgeTone } from '../../components/ui';

const ACTION_LABELS: Record<string, MessageKey> = {
  payment: 'approval.action.payment',
  send_message: 'approval.action.send_message',
  delete: 'approval.action.delete',
  commit: 'approval.action.commit',
};

const ACTION_TONES: Record<string, BadgeTone> = {
  payment: 'danger',
  delete: 'danger',
  commit: 'warning',
  send_message: 'warning',
};

/** 动作线值的标签 key；未登记的线值返回 undefined，由调用方原样展示线值（后端新增动作时前端不崩）。 */
export function approvalActionLabel(action: string): MessageKey | undefined {
  return ACTION_LABELS[action];
}

/** 动作对应 Badge 语义色；未登记线值用中性色。 */
export function approvalActionTone(action: string): BadgeTone {
  return ACTION_TONES[action] ?? 'neutral';
}
