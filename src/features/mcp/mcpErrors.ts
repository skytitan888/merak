// SPDX-License-Identifier: MIT

/**
 * MCP 错误码 → 本地化文案 key（M1S16 起，i18n 迁移于 M1S6）。
 *
 * 后端 McpRuntimeError/AppError 的 code() 是稳定线值（见 src-tauri/src/mcp/error.rs、
 * ipc/commands.rs），前端只按 code 映射，不解析英文 message；未知 code 回落通用文案
 * 并保留原始 message 供排查。M1S16 先覆盖审批链相关两个码，其余运行时码随用到随补。
 *
 * 纯函数模块不能调 useI18n：本表只存 MessageKey，由消费组件 t() 翻译。
 */
import type { MessageKey } from '../../lib/i18n';
import type { AppError } from '../../lib/ipc';

/** docs/setup.md 落地手册；MCP/审批排障统一指向该文件。 */
export const MCP_DOC_REF = 'docs/setup.md';

interface LocalizedError {
  /** 面向用户的说明 key（不含密钥等敏感信息）。 */
  textKey: MessageKey;
  /** 未知 code 时回填到 {code} 占位符的原始错误码；已知码为 undefined。 */
  code?: string;
  /** 下一步排查动作 key。 */
  actionKey: MessageKey;
  /** 文档参考。 */
  doc: string;
}

const ERROR_TABLE: Record<string, LocalizedError> = {
  // 人工在审批弹窗拒绝（mcp/error.rs Denied 变体）。
  'mcp.runtime.approval_denied': {
    textKey: 'mcpErrors.approvalDenied.text',
    actionKey: 'mcpErrors.approvalDenied.action',
    doc: MCP_DOC_REF,
  },
  // 前端对一个已不存在或已裁决的审批请求再次提交（ipc/commands.rs）。
  'approval.unknown_request': {
    textKey: 'mcpErrors.unknownRequest.text',
    actionKey: 'mcpErrors.unknownRequest.action',
    doc: MCP_DOC_REF,
  },
};

const FALLBACK: LocalizedError = {
  textKey: 'mcpErrors.fallback.text',
  actionKey: 'mcpErrors.fallback.action',
  doc: MCP_DOC_REF,
};

/** 把后端 AppError 映射为本地化 key；输入 null/undefined 时返回 null。 */
export function localizeMcpError(error: AppError | null | undefined): LocalizedError | null {
  if (!error) return null;
  const mapped = ERROR_TABLE[error.code];
  if (mapped) return mapped;
  // 未知码：换用带 {code} 占位符的 fallback 文案并携带原始 code，供组件插值。
  return { ...FALLBACK, textKey: 'mcpErrors.fallback.textWithCode', code: error.code };
}
