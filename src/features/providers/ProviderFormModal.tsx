// SPDX-License-Identifier: MIT

/**
 * Provider 创建/编辑对话框（E4S2）。
 * 受控 Modal：open/onClose 由父级管理；提交成功后父级刷新列表并关闭。
 * 编辑态锁定 id（后端主键），API key 不回读明文，留空表示不修改。
 */
import { useEffect } from 'react';

import { Button, Input, Modal, Select } from '../../components/ui';
import { useI18n } from '../../lib/i18n';
import type { MessageKey } from '../../lib/i18n';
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

const KIND_OPTIONS: { value: ProviderKind; labelKey: MessageKey }[] = [
  { value: 'openai', labelKey: 'providers.form.kind.openai' },
  { value: 'anthropic', labelKey: 'providers.form.kind.anthropic' },
  { value: 'openai_compatible', labelKey: 'providers.form.kind.openaiCompatible' },
];

export function ProviderFormModal({ open, onClose, onSaved, existing }: ProviderFormModalProps) {
  const { t } = useI18n();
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
      title={
        isEdit
          ? t('providers.form.titleEdit', { id: existing?.id ?? '' })
          : t('providers.form.titleCreate')
      }
      footer={
        <>
          <Button variant="tertiary" onClick={onClose} disabled={submitting}>
            {t('common.cancel')}
          </Button>
          <Button
            variant="primary"
            onClick={handleSave}
            loading={submitting}
            loadingLabel={t('providers.form.saving')}
          >
            {t('providers.form.save')}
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
          placeholder={t('providers.form.idPlaceholder')}
          autoComplete="off"
        />
        <Input
          label={t('providers.form.displayNameLabel')}
          value={values.displayName}
          onChange={(e) => patch('displayName', e.target.value)}
          {...(errors.displayName ? { error: errors.displayName } : {})}
          placeholder={t('providers.form.displayNamePlaceholder')}
          autoComplete="off"
        />
        <Select
          label={t('providers.form.kindLabel')}
          value={values.kind}
          onChange={(e) => patch('kind', e.target.value as ProviderKind)}
          options={KIND_OPTIONS.map((option) => ({
            value: option.value,
            label: t(option.labelKey),
          }))}
        />
        <Input
          label={t('providers.form.baseUrlLabel')}
          value={values.baseUrl}
          onChange={(e) => patch('baseUrl', e.target.value)}
          {...(errors.baseUrl ? { error: errors.baseUrl } : {})}
          placeholder={t('providers.form.baseUrlPlaceholder')}
          autoComplete="off"
          spellCheck={false}
        />

        <div className="mk-provider-form__field">
          <Input
            label={t('providers.form.defaultModelLabel')}
            value={values.defaultModel}
            onChange={(e) => patch('defaultModel', e.target.value)}
            placeholder={t('providers.form.defaultModelPlaceholder')}
            autoComplete="off"
          />
          {isEdit ? (
            <div className="mk-provider-form__model-picker">
              <Button
                type="button"
                size="sm"
                variant="secondary"
                loading={loadingModels}
                loadingLabel={t('providers.form.fetching')}
                onClick={() => void fetchModels()}
              >
                {t('providers.form.fetchModels')}
              </Button>
              {remoteModels.length > 0 ? (
                <Select
                  label={t('providers.form.pickModelLabel')}
                  value={
                    remoteModels.some((m) => m.id === values.defaultModel)
                      ? values.defaultModel
                      : ''
                  }
                  onChange={(e) => {
                    const picked = remoteModels.find((m) => m.id === e.target.value);
                    if (picked) patch('defaultModel', picked.id);
                  }}
                  placeholder={t('providers.form.pickModelPlaceholder')}
                  options={remoteModels.map((m) => ({
                    value: m.id,
                    label: m.displayName ? `${m.id}（${m.displayName}）` : m.id,
                  }))}
                />
              ) : null}
              {modelFetchError ? (
                <p className="mk-provider-form__model-error" role="alert">
                  {t('providers.form.modelFetchFailed', { message: modelFetchError })}
                </p>
              ) : null}
              <p className="mk-provider-form__hint">{t('providers.form.hintAfterCreate')}</p>
            </div>
          ) : (
            <p className="mk-provider-form__hint">{t('providers.form.hintBeforeCreate')}</p>
          )}
        </div>
        <div className="mk-provider-form__field">
          <Input
            label={t('providers.form.apiKeyLabel')}
            type="password"
            value={values.apiKey}
            onChange={(e) => patch('apiKey', e.target.value)}
            {...(errors.apiKey ? { error: errors.apiKey } : {})}
            placeholder={isEdit ? t('providers.form.apiKeyPlaceholderEdit') : 'sk-... / cpk-...'}
            autoComplete="off"
            spellCheck={false}
          />
          <p className="mk-provider-form__hint">
            {isEdit ? t('providers.form.apiKeyHintEdit') : t('providers.form.apiKeyHintCreate')}
          </p>
        </div>
      </div>
    </Modal>
  );
}
