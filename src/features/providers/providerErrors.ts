// SPDX-License-Identifier: MIT

/**
 * Provider 错误码 → 本地化文案 key（E4S3；i18n 迁移于 M1S6）。
 *
 * 后端 ProviderError/ProviderConfigError 的 code() 是稳定线值（见 providers/error.rs、
 * core/provider/error.rs），前端只按 code 映射，不解析英文 message；未知 code 回落到通用文案
 * 并保留原始 message 供排查。每条文案给一个排查动作与文档章节锚点（docs/setup.md §21）。
 *
 * 纯函数模块不能调 useI18n：本表只存 MessageKey，由消费组件 t() 翻译。
 */
import type { MessageKey } from '../../lib/i18n';
import type { AppError } from '../../lib/ipc';

/** docs/setup.md 内 provider 排障章节锚点；所有 provider 错误统一指向该章。技术标识符不译。 */
export const PROVIDER_DOC_ANCHOR = 'docs/setup.md#21-三家模型-provider-适配e4s22026-11-21-落地'; // i18n-ignore 文档锚点是稳定技术标识符，含中文 slug 但不可翻译

interface LocalizedError {
  /** 面向用户的说明 key（不含密钥等敏感信息）。 */
  textKey: MessageKey;
  /** 未知 code 时回填到 {code} 占位符的原始错误码；已知码为 undefined。 */
  code?: string;
  /** 下一步排查动作 key。 */
  actionKey: MessageKey;
  /** 文档锚点。 */
  doc: string;
}

const ERROR_TABLE: Record<string, LocalizedError> = {
  // ---- 运行时调用错误（providers/error.rs）----
  'provider.auth_failed': {
    textKey: 'providerErrors.authFailed.text',
    actionKey: 'providerErrors.authFailed.action',
    doc: PROVIDER_DOC_ANCHOR,
  },
  'provider.rate_limited': {
    textKey: 'providerErrors.rateLimited.text',
    actionKey: 'providerErrors.rateLimited.action',
    doc: PROVIDER_DOC_ANCHOR,
  },
  'provider.network': {
    textKey: 'providerErrors.network.text',
    actionKey: 'providerErrors.network.action',
    doc: PROVIDER_DOC_ANCHOR,
  },
  'provider.timeout': {
    textKey: 'providerErrors.timeout.text',
    actionKey: 'providerErrors.timeout.action',
    doc: PROVIDER_DOC_ANCHOR,
  },
  'provider.cancelled': {
    textKey: 'providerErrors.cancelled.text',
    actionKey: 'providerErrors.cancelled.action',
    doc: PROVIDER_DOC_ANCHOR,
  },
  'provider.bad_request': {
    textKey: 'providerErrors.badRequest.text',
    actionKey: 'providerErrors.badRequest.action',
    doc: PROVIDER_DOC_ANCHOR,
  },
  'provider.unsupported': {
    textKey: 'providerErrors.unsupported.text',
    actionKey: 'providerErrors.unsupported.action',
    doc: PROVIDER_DOC_ANCHOR,
  },
  'provider.unknown': {
    textKey: 'providerErrors.unknown.text',
    actionKey: 'providerErrors.unknown.action',
    doc: PROVIDER_DOC_ANCHOR,
  },
  // ---- 配置仓储错误（core/provider/error.rs）----
  'provider.invalid_config': {
    textKey: 'providerErrors.invalidConfig.text',
    actionKey: 'providerErrors.invalidConfig.action',
    doc: PROVIDER_DOC_ANCHOR,
  },
  'provider.not_found': {
    textKey: 'providerErrors.notFound.text',
    actionKey: 'providerErrors.notFound.action',
    doc: PROVIDER_DOC_ANCHOR,
  },
  'provider.storage_error': {
    textKey: 'providerErrors.storageError.text',
    actionKey: 'providerErrors.storageError.action',
    doc: PROVIDER_DOC_ANCHOR,
  },
  'provider.vault_error': {
    textKey: 'providerErrors.vaultError.text',
    actionKey: 'providerErrors.vaultError.action',
    doc: PROVIDER_DOC_ANCHOR,
  },
  'provider.serde_error': {
    textKey: 'providerErrors.serdeError.text',
    actionKey: 'providerErrors.serdeError.action',
    doc: PROVIDER_DOC_ANCHOR,
  },
  // ---- 连接自测的专用码（ipc/commands.rs）----
  'provider.invalid_id': {
    textKey: 'providerErrors.invalidId.text',
    actionKey: 'providerErrors.invalidId.action',
    doc: PROVIDER_DOC_ANCHOR,
  },
  'provider.empty_model_list': {
    textKey: 'providerErrors.emptyModelList.text',
    actionKey: 'providerErrors.emptyModelList.action',
    doc: PROVIDER_DOC_ANCHOR,
  },
};

const FALLBACK: LocalizedError = {
  textKey: 'providerErrors.fallback.text',
  actionKey: 'providerErrors.fallback.action',
  doc: PROVIDER_DOC_ANCHOR,
};

/** 把后端 AppError 映射为本地化 key；输入 null/undefined 时返回 null。 */
export function localizeProviderError(error: AppError | null | undefined): LocalizedError | null {
  if (!error) return null;
  const mapped = ERROR_TABLE[error.code];
  if (mapped) return mapped;
  // 未知码：换用带 {code} 占位符的 fallback 文案并携带原始 code，供组件插值。
  return { ...FALLBACK, textKey: 'providerErrors.fallback.textWithCode', code: error.code };
}
