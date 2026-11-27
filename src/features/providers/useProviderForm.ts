// SPDX-License-Identifier: MIT

/**
 * Provider 表单状态 hook（E4S2）。
 *
 * 承载创建/编辑对话框的受控表单：id/显示名/厂商类型/base URL/默认模型/API key。
 * 与后端 ProviderConfig.validate 对齐的前端前置校验：
 * - id 与显示名必填，id 仅允许字母数字与 . _ - 且字母数字开头；
 * - openai_compatible 必须给 http(s) base URL，官方厂商留空走内置默认端点；
 * - API key 创建时必填、编辑时留空表示"不修改现有密钥"（后端 None 语义），
 *   密钥明文只进保险库、读模型绝不回传，故编辑态不回填。
 */
import { useCallback, useMemo, useState } from 'react';

import { useI18n } from '../../lib/i18n';
import { ipc, isTauriRuntime } from '../../lib/ipc';
import type { ProviderInfo, ProviderInput, ProviderKind, ProviderModel } from '../../lib/ipc';

export interface ProviderFormValues {
  id: string;
  displayName: string;
  kind: ProviderKind;
  baseUrl: string;
  defaultModel: string;
  /** 明文 key，仅创建/轮换时携带；编辑态留空=不变。 */
  apiKey: string;
}

export interface ProviderFormErrors {
  id?: string;
  displayName?: string;
  baseUrl?: string;
  apiKey?: string;
}

export type SubmitOutcome = { ok: true } | { ok: false; message: string };

const EMPTY_VALUES: ProviderFormValues = {
  id: '',
  displayName: '',
  kind: 'openai_compatible',
  baseUrl: '',
  defaultModel: '',
  apiKey: '',
};

function valuesFromExisting(existing: ProviderInfo): ProviderFormValues {
  return {
    id: existing.id,
    displayName: existing.displayName,
    kind: existing.kind,
    // 读模型 baseUrl 为 null（官方默认端点）时表单留空。
    baseUrl: existing.baseUrl ?? '',
    // 回填已保存的默认模型，避免编辑保存时被静默清空；无值留空。
    defaultModel: existing.defaultModel ?? '',
    // 密钥不回读，编辑态留空由后端解释为"不变"。
    apiKey: '',
  };
}

export function useProviderForm(existing?: ProviderInfo) {
  const { t } = useI18n();
  const initial: ProviderFormValues = useMemo(
    () => (existing ? valuesFromExisting(existing) : { ...EMPTY_VALUES }),
    [existing]
  );

  const [values, setValues] = useState<ProviderFormValues>(initial);
  const [errors, setErrors] = useState<ProviderFormErrors>({});
  const [submitting, setSubmitting] = useState(false);

  const patch = useCallback(
    <K extends keyof ProviderFormValues>(field: K, value: ProviderFormValues[K]) => {
      setValues((prev) => ({ ...prev, [field]: value }));
    },
    []
  );

  const reset = useCallback(() => {
    setValues(initial);
    setErrors({});
  }, [initial]);

  const validate = useCallback((): ProviderFormErrors => {
    const next: ProviderFormErrors = {};
    if (!values.id.trim()) next.id = t('providers.form.error.idRequired');
    else if (!/^[a-zA-Z0-9][a-zA-Z0-9._-]*$/.test(values.id.trim()))
      next.id = t('providers.form.error.idPattern');
    if (!values.displayName.trim())
      next.displayName = t('providers.form.error.displayNameRequired');

    const base = values.baseUrl.trim();
    if (values.kind === 'openai_compatible') {
      if (!base) next.baseUrl = t('providers.form.error.baseUrlRequired');
      else if (!/^https?:\/\/.+/i.test(base))
        next.baseUrl = t('providers.form.error.baseUrlScheme');
    } else if (base && !/^https?:\/\/.+/i.test(base)) {
      next.baseUrl = t('providers.form.error.baseUrlScheme');
    }

    // 创建必填 key；编辑态留空=不变（hasSecret 为 true 时允许空）。
    if (!existing && !values.apiKey.trim()) {
      next.apiKey = t('providers.form.error.apiKeyRequired');
    }
    return next;
  }, [existing, t, values]);

  const submit = useCallback(async (): Promise<SubmitOutcome> => {
    if (!isTauriRuntime()) {
      return { ok: false, message: 'Native bridge unavailable. Run `pnpm tauri:dev`.' };
    }
    const found = validate();
    setErrors(found);
    if (Object.keys(found).length > 0) {
      return { ok: false, message: t('providers.form.error.invalid') };
    }

    const base = values.baseUrl.trim();
    const model = values.defaultModel.trim();
    const input: ProviderInput = {
      id: values.id.trim(),
      displayName: values.displayName.trim(),
      kind: values.kind,
      // exactOptionalPropertyTypes：空值显式给 null，不给 undefined。
      baseUrl: base ? base : null,
      defaultModel: model ? model : null,
      // 创建：非空 key 必带；编辑：留空给 null（后端 None=不动密钥），填了即轮换。
      apiKey: values.apiKey.trim() ? values.apiKey.trim() : null,
    };

    setSubmitting(true);
    try {
      if (existing) {
        await ipc.updateProvider(input);
      } else {
        await ipc.createProvider(input);
      }
      return { ok: true };
    } catch (e) {
      const appError = e as { code?: string; message?: string };
      return { ok: false, message: appError.message ?? appError.code ?? String(e) };
    } finally {
      setSubmitting(false);
    }
  }, [existing, t, validate, values]);

  // 编辑态才可能拉取端点模型（配置已保存、key 已入 vault）；创建态无 id 可测，保持手填。
  const [remoteModels, setRemoteModels] = useState<ProviderModel[]>([]);
  const [loadingModels, setLoadingModels] = useState(false);
  const [modelFetchError, setModelFetchError] = useState<string | null>(null);

  const fetchModels = useCallback(async (): Promise<void> => {
    if (!existing || !isTauriRuntime()) return;
    setLoadingModels(true);
    setModelFetchError(null);
    try {
      const list = await ipc.listProviderModels(existing.id);
      setRemoteModels(list);
    } catch (e) {
      const appError = e as { code?: string; message?: string };
      setModelFetchError(appError.message ?? appError.code ?? String(e));
    } finally {
      setLoadingModels(false);
    }
  }, [existing]);

  return {
    values,
    errors,
    submitting,
    patch,
    reset,
    submit,
    remoteModels,
    loadingModels,
    modelFetchError,
    fetchModels,
    isEdit: Boolean(existing),
  };
}
