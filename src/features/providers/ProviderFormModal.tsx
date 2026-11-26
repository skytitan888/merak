// SPDX-License-Identifier: MIT

/**
 * Provider 创建/编辑对话框（E4S2）。
 * 受控 Modal：open/onClose 由父级管理；提交成功后父级刷新列表并关闭。
 * 编辑态锁定 id（后端主键），API key 不回读明文，留空表示不修改。
 */
import { useEffect } from 'react';

import { Button, Input, Modal, Select } from '../../components/ui';
import type { ProviderInfo, ProviderKind } from '../../lib/ipc';
import { useProviderForm } from './useProviderForm';
import './providers.css';

interface ProviderFormModalProps {
  open: boolean;
  onClose: () => void;
  onSaved: () => void;
  /** 传入即编辑模式，省略即创建模式。 */
  existing?: ProviderInfo;
}

const KIND_OPTIONS: { value: ProviderKind; label: string }[] = [
  { value: 'openai', label: 'OpenAI（官方端点）' },
  { value: 'anthropic', label: 'Anthropic（官方端点）' },
  { value: 'openai_compatible', label: 'OpenAI 兼容（自定义 base URL）' },
];

export function ProviderFormModal({ open, onClose, onSaved, existing }: ProviderFormModalProps) {
  const {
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
    isEdit,
  } = useProviderForm(existing);

  // 每次打开重置到初始值（切换不同 provider 编辑时也拿到正确初值）。
  useEffect(() => {
    if (open) reset();
  }, [open, reset]);

  const handleSave = (): void => {
    void submit().then((outcome) => {
      if (outcome.ok) {
        onSaved();
        onClose();
      }
    });
  };

  return (
    <Modal
      open={open}
      onClose={onClose}
      title={isEdit ? `编辑 provider · ${existing?.id ?? ''}` : '新增模型 provider'}
      footer={
        <>
          <Button variant="tertiary" onClick={onClose} disabled={submitting}>
            取消
          </Button>
          <Button variant="primary" onClick={handleSave} loading={submitting} loadingLabel="保存中">
            保存
          </Button>
        </>
      }
    >
      <div className="mk-provider-form">
        <Input
          label="Provider ID"
          value={values.id}
          onChange={(e) => patch('id', e.target.value)}
          {...(errors.id ? { error: errors.id } : {})}
          disabled={isEdit}
          placeholder="例如 agnes"
          autoComplete="off"
        />
        <Input
          label="显示名"
          value={values.displayName}
          onChange={(e) => patch('displayName', e.target.value)}
          {...(errors.displayName ? { error: errors.displayName } : {})}
          placeholder="例如 Agnes 网关"
          autoComplete="off"
        />
        <Select
          label="厂商类型"
          value={values.kind}
          onChange={(e) => patch('kind', e.target.value as ProviderKind)}
          options={KIND_OPTIONS}
        />
        <Input
          label="Base URL（兼容端点必填，官方厂商留空走默认）"
          value={values.baseUrl}
          onChange={(e) => patch('baseUrl', e.target.value)}
          {...(errors.baseUrl ? { error: errors.baseUrl } : {})}
          placeholder="例如 https://api.example.com/v1"
          autoComplete="off"
          spellCheck={false}
        />

        <div className="mk-provider-form__field">
          <Input
            label="默认模型 id（可手填，或从端点拉取后选择）"
            value={values.defaultModel}
            onChange={(e) => patch('defaultModel', e.target.value)}
            placeholder="例如 agnes-3.0-flash"
            autoComplete="off"
          />
          {isEdit ? (
            <div className="mk-provider-form__model-picker">
              <Button
                type="button"
                size="sm"
                variant="secondary"
                loading={loadingModels}
                loadingLabel="拉取中"
                onClick={() => void fetchModels()}
              >
                拉取端点模型
              </Button>
              {remoteModels.length > 0 ? (
                <Select
                  label="选择已拉取的模型（选中即回填）"
                  value={
                    remoteModels.some((m) => m.id === values.defaultModel)
                      ? values.defaultModel
                      : ''
                  }
                  onChange={(e) => {
                    const picked = remoteModels.find((m) => m.id === e.target.value);
                    if (picked) patch('defaultModel', picked.id);
                  }}
                  placeholder="选择模型…"
                  options={remoteModels.map((m) => ({
                    value: m.id,
                    label: m.displayName ? `${m.id}（${m.displayName}）` : m.id,
                  }))}
                />
              ) : null}
              {modelFetchError ? (
                <p className="mk-provider-form__model-error" role="alert">
                  模型拉取失败：{modelFetchError}
                </p>
              ) : null}
              <p className="mk-provider-form__hint">
                创建后才能拉取；也可直接手填模型 id，不依赖列表。
              </p>
            </div>
          ) : (
            <p className="mk-provider-form__hint">保存 provider 后可在编辑时从端点拉取模型列表。</p>
          )}
        </div>
        <div className="mk-provider-form__field">
          <Input
            label="API key（只存系统保险库，不回显）"
            type="password"
            value={values.apiKey}
            onChange={(e) => patch('apiKey', e.target.value)}
            {...(errors.apiKey ? { error: errors.apiKey } : {})}
            placeholder={isEdit ? '留空表示不修改现有 key' : 'sk-... / cpk-...'}
            autoComplete="off"
            spellCheck={false}
          />
          <p className="mk-provider-form__hint">
            {isEdit
              ? '编辑模式下密钥不回显；填写即轮换，留空保持不变。'
              : '明文仅写入平台凭据库，配置与日志都不会保存它。'}
          </p>
        </div>
      </div>
    </Modal>
  );
}
