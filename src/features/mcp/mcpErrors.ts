// SPDX-License-Identifier: MIT

/**
 * MCP 错误码 → 中文可诊断文案（M1S16 起）。
 *
 * 后端 McpRuntimeError/AppError 的 code() 是稳定线值（见 src-tauri/src/mcp/error.rs、
 * ipc/commands.rs），前端只按 code 映射，不解析英文 message；未知 code 回落通用文案
 * 并保留原始 message 供排查。M1S16 先覆盖审批链相关两个码，其余运行时码随用到随补。
 */
import type { AppError } from '../../lib/ipc';

/** docs/setup.md 落地手册；MCP/审批排障统一指向该文件。 */
export const MCP_DOC_REF = 'docs/setup.md';

interface LocalizedError {
  /** 面向用户的中文说明（不含密钥等敏感信息）。 */
  text: string;
  /** 下一步排查动作。 */
  action: string;
  /** 文档参考。 */
  doc: string;
}

const ERROR_TABLE: Record<string, LocalizedError> = {
  // 人工在审批弹窗拒绝（mcp/error.rs Denied 变体）。
  'mcp.runtime.approval_denied': {
    text: '工具调用已被审批策略拒绝：该动作需要人工确认，本次裁决为拒绝。',
    action:
      '如确需执行，请重新发起并在审批弹窗选择允许；检查工具名是否命中硬暂停动作（付款/发信/删除/提交）。',
    doc: MCP_DOC_REF,
  },
  // 前端对一个已不存在或已裁决的审批请求再次提交（ipc/commands.rs）。
  'approval.unknown_request': {
    text: '审批请求不存在或已经处理过，无法重复裁决。',
    action: '刷新待决审批列表后重试；若弹窗来自旧请求，关闭即可。',
    doc: MCP_DOC_REF,
  },
};

const FALLBACK: LocalizedError = {
  text: '操作失败，未识别的错误码。',
  action: '展开下方原始错误消息排查，或查阅落地手册。',
  doc: MCP_DOC_REF,
};

/** 把后端 AppError 映射为本地化说明；输入 null/undefined 时返回 null。 */
export function localizeMcpError(error: AppError | null | undefined): LocalizedError | null {
  if (!error) return null;
  return (
    ERROR_TABLE[error.code] ?? { ...FALLBACK, text: `${FALLBACK.text}（code: ${error.code}）` }
  );
}
