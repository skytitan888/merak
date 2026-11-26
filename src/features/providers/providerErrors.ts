// SPDX-License-Identifier: MIT

/**
 * Provider 错误码 → 中文可诊断文案 + 文档锚点（E4S3）。
 *
 * 后端 ProviderError/ProviderConfigError 的 code() 是稳定线值（见 providers/error.rs、
 * core/provider/error.rs），前端只按 code 映射，不解析英文 message；未知 code 回落到通用文案
 * 并保留原始 message 供排查。每条文案给一个排查动作与文档章节锚点（docs/setup.md §21）。
 */
import type { AppError } from '../../lib/ipc';

/** docs/setup.md 内 provider 排障章节锚点；所有 provider 错误统一指向该章。 */
export const PROVIDER_DOC_ANCHOR = 'docs/setup.md#21-三家模型-provider-适配e4s22026-11-21-落地';

interface LocalizedError {
  /** 面向用户的中文说明（不含密钥等敏感信息）。 */
  text: string;
  /** 下一步排查动作。 */
  action: string;
  /** 文档锚点。 */
  doc: string;
}

const ERROR_TABLE: Record<string, LocalizedError> = {
  // ---- 运行时调用错误（providers/error.rs）----
  'provider.auth_failed': {
    text: '鉴权失败：API key 无效、过期或未授权访问该模型。',
    action: '在编辑对话框重新填写 API key，并确认账号已开通所选模型。',
    doc: PROVIDER_DOC_ANCHOR,
  },
  'provider.rate_limited': {
    text: '触发限流：服务端暂时拒绝请求。',
    action: '稍候重试；若持续出现，检查套餐配额或更换 base URL。',
    doc: PROVIDER_DOC_ANCHOR,
  },
  'provider.network': {
    text: '网络错误：无法连接到 base URL（代理、DNS 或服务不可达）。',
    action: '核对 base URL 是否可访问；本机若有代理（如 127.0.0.1:7890）需确认代理在运行。',
    doc: PROVIDER_DOC_ANCHOR,
  },
  'provider.timeout': {
    text: '请求超时：服务端在限定时间内没有响应。',
    action: '稍后重试，或检查网络延迟与端点可用性。',
    doc: PROVIDER_DOC_ANCHOR,
  },
  'provider.cancelled': {
    text: '请求已被取消。',
    action: '这通常是用户主动中断，无需处理。',
    doc: PROVIDER_DOC_ANCHOR,
  },
  'provider.bad_request': {
    text: '请求参数被服务端拒绝（模型 id、参数或消息格式不合法）。',
    action: '核对默认模型 id 是否在该端点的模型列表内，以及 base URL 路径（通常以 /v1 结尾）。',
    doc: PROVIDER_DOC_ANCHOR,
  },
  'provider.unsupported': {
    text: '该 provider 不支持此操作。',
    action: '确认厂商类型与端点协议匹配（Anthropic 用 Messages，OpenAI 兼容用 Chat Completions）。',
    doc: PROVIDER_DOC_ANCHOR,
  },
  'provider.unknown': {
    text: '服务端返回了未归类的错误。',
    action: '展开下方原始错误码与消息排查，或查阅文档 §21。',
    doc: PROVIDER_DOC_ANCHOR,
  },
  // ---- 配置仓储错误（core/provider/error.rs）----
  'provider.invalid_config': {
    text: '配置不合法：字段校验未通过。',
    action: '检查 ID、显示名与 base URL（兼容端点必须是 http(s):// 开头）。',
    doc: PROVIDER_DOC_ANCHOR,
  },
  'provider.not_found': {
    text: 'provider 不存在或已被删除。',
    action: '刷新列表后重试。',
    doc: PROVIDER_DOC_ANCHOR,
  },
  'provider.storage_error': {
    text: '本地数据库写入/读取失败。',
    action: '重启应用；若持续出现，检查数据目录权限与磁盘空间。',
    doc: PROVIDER_DOC_ANCHOR,
  },
  'provider.vault_error': {
    text: '系统保险库（凭据存储）访问失败。',
    action: '确认操作系统凭据服务可用（Windows 凭据管理器），稍后重试。',
    doc: PROVIDER_DOC_ANCHOR,
  },
  'provider.serde_error': {
    text: '配置序列化失败。',
    action: '这是内部错误，请连同下方原始消息反馈。',
    doc: PROVIDER_DOC_ANCHOR,
  },
  // ---- 连接自测的专用码（ipc/commands.rs）----
  'provider.invalid_id': {
    text: 'provider id 为空，无法发起连接自测。',
    action: '退出对话框后重新选择一个已保存的 provider 再测；若复现请刷新列表。',
    doc: PROVIDER_DOC_ANCHOR,
  },
  'provider.empty_model_list': {
    text: '连接成功但端点没有返回任何模型。',
    action: '确认该 key 有权限列出模型，或直接手填模型 id 后再测对话。',
    doc: PROVIDER_DOC_ANCHOR,
  },
};

const FALLBACK: LocalizedError = {
  text: '操作失败，未识别的错误码。',
  action: '展开下方原始错误消息排查，或查阅文档 §21。',
  doc: PROVIDER_DOC_ANCHOR,
};

/** 把后端 AppError 映射为本地化说明；输入 null/undefined 时返回 null。 */
export function localizeProviderError(error: AppError | null | undefined): LocalizedError | null {
  if (!error) return null;
  return (
    ERROR_TABLE[error.code] ?? { ...FALLBACK, text: `${FALLBACK.text}（code: ${error.code}）` }
  );
}
