// SPDX-License-Identifier: MIT

/**
 * 单个 provider 卡片（E4S2）：厂商徽章 + 密钥状态 + 连接测试 + 可展开模型列表。
 *
 * 与 MCP 卡片的差异：provider 没有常驻连接态，连通性是一次性自测（testConnection），
 * 结果以行内徽章呈现（成功带延迟、失败带稳定错误码），不使用后台状态事件。
 */
import { useState } from 'react';

import { Badge, Button, SkeletonText } from '../../components/ui';
import type { BadgeTone } from '../../components/ui';
import { useI18n } from '../../lib/i18n';
import type { MessageKey } from '../../lib/i18n';
import type {
  AppError,
  ConnectionTestResult,
  ProviderInfo,
  ProviderKind,
  ProviderModel,
} from '../../lib/ipc';
import { PROVIDER_DOC_ANCHOR, localizeProviderError } from './providerErrors';

interface ProviderCardProps {
  provider: ProviderInfo;
  busy: boolean;
  /** 该卡是否为当前激活的对话 provider。 */
  isActive: boolean;
  /** 激活/清除激活动作进行中（列表级 busy，所有卡片禁用切换）。 */
  activeSwitching: boolean;
  onSetActive: (id: string | null) => Promise<boolean>;
  onTest: (id: string) => Promise<ConnectionTestResult | null>;
  onListModels: (id: string) => Promise<ProviderModel[] | null>;
  onEdit: (provider: ProviderInfo) => void;
  onDelete: (id: string) => void;
}

const KIND_LABEL: Record<ProviderKind, MessageKey> = {
  openai: 'providers.card.kind.openai',
  anthropic: 'providers.card.kind.anthropic',
  openai_compatible: 'providers.card.kind.openaiCompatible',
};

const KIND_TONE: Record<ProviderKind, BadgeTone> = {
  openai: 'accent',
  anthropic: 'info',
  openai_compatible: 'neutral',
};

export function ProviderCard({
  provider,
  busy,
  isActive,
  activeSwitching,
  onSetActive,
  onTest,
  onListModels,
  onEdit,
  onDelete,
}: ProviderCardProps): React.JSX.Element {
  const { t } = useI18n();
  const [test, setTest] = useState<ConnectionTestResult | null>(null);
  const [testing, setTesting] = useState(false);
  const [models, setModels] = useState<ProviderModel[] | null>(null);
  const [modelsLoading, setModelsLoading] = useState(false);
  const [modelsError, setModelsError] = useState<string | null>(null);
  const [showModels, setShowModels] = useState(false);

  const handleTest = (): void => {
    setTesting(true);
    setTest(null);
    void onTest(provider.id).then((result) => {
      setTest(result);
      setTesting(false);
    });
  };

  const toggleModels = (): void => {
    const next = !showModels;
    setShowModels(next);
    if (next && models === null) {
      setModelsLoading(true);
      setModelsError(null);
      void onListModels(provider.id).then((list) => {
        if (list === null) {
          setModelsError(t('providers.card.modelsLoadError'));
        } else {
          setModels(list);
        }
        setModelsLoading(false);
      });
    }
  };

  return (
    <article className="mk-provider-card">
      <div className="mk-provider-card__head">
        <div className="mk-provider-card__title-wrap">
          <h3 className="mk-provider-card__title">{provider.displayName}</h3>
          <Badge tone={KIND_TONE[provider.kind]}>{t(KIND_LABEL[provider.kind])}</Badge>
          <Badge tone={provider.hasSecret ? 'success' : 'warning'} dot>
            {provider.hasSecret ? t('providers.card.secretSet') : t('providers.card.secretMissing')}
          </Badge>
          {isActive ? (
            <Badge tone="accent" dot>
              {t('providers.card.activeBadge')}
            </Badge>
          ) : null}
        </div>
        <div className="mk-provider-card__actions">
          {isActive ? (
            <Button
              size="sm"
              variant="tertiary"
              disabled={busy || activeSwitching}
              loading={activeSwitching}
              loadingLabel={t('providers.card.switching')}
              onClick={() => void onSetActive(null)}
            >
              {t('providers.card.switchBackMock')}
            </Button>
          ) : (
            <Button
              size="sm"
              variant="secondary"
              disabled={busy || activeSwitching}
              loading={activeSwitching}
              loadingLabel={t('providers.card.switching')}
              onClick={() => void onSetActive(provider.id)}
            >
              {t('providers.card.setActive')}
            </Button>
          )}
          <Button
            size="sm"
            variant="primary"
            onClick={handleTest}
            loading={testing}
            loadingLabel={t('providers.card.testing')}
            disabled={busy}
          >
            {t('providers.card.testConnection')}
          </Button>
          <Button size="sm" variant="tertiary" disabled={busy} onClick={() => onEdit(provider)}>
            {t('providers.card.edit')}
          </Button>
          <Button size="sm" variant="danger" disabled={busy} onClick={() => onDelete(provider.id)}>
            {t('providers.card.delete')}
          </Button>
        </div>
      </div>

      <dl className="mk-provider-card__meta">
        <div>
          <dt>ID</dt>
          <dd>
            <code>{provider.id}</code>
          </dd>
        </div>
        <div>
          <dt>Base URL</dt>
          <dd>
            <code>{provider.baseUrl ?? t('providers.card.builtinEndpoint')}</code>
          </dd>
        </div>
      </dl>

      {test ? (
        <div className="mk-provider-card__test" role="status">
          {test.ok ? (
            <Badge tone="success">
              {t('providers.card.connectionSuccess')}
              {typeof test.latencyMs === 'number' ? ` · ${test.latencyMs} ms` : ''}
            </Badge>
          ) : (
            <Badge tone="danger">{t('providers.card.connectionFailed')}</Badge>
          )}
          {test.error ? <ProviderTestError error={test.error} ok={test.ok} /> : null}
        </div>
      ) : null}

      <button
        type="button"
        className="mk-provider-card__toggle"
        onClick={toggleModels}
        aria-expanded={showModels}
      >
        {showModels ? t('providers.card.hideModels') : t('providers.card.showModels')}
      </button>

      {showModels ? (
        <div className="mk-provider-card__models">
          {modelsLoading ? (
            <SkeletonText lines={2} />
          ) : modelsError ? (
            <p className="mk-provider-card__models-error" role="alert">
              {modelsError}
            </p>
          ) : models && models.length > 0 ? (
            <ul className="mk-provider-models">
              {models.map((model) => (
                <li key={model.id} className="mk-provider-models__item">
                  <code className="mk-provider-models__name">{model.id}</code>
                  {model.displayName ? (
                    <span className="mk-provider-models__desc">{model.displayName}</span>
                  ) : null}
                </li>
              ))}
            </ul>
          ) : (
            <p className="mk-provider-card__models-error">{t('providers.card.noModels')}</p>
          )}
        </div>
      ) : null}
    </article>
  );
}

/** 连接自测错误的本地化呈现：说明 key + 排查动作 key + 文档锚点，并保留原始稳定码。 */
function ProviderTestError({ error, ok }: { error: AppError; ok: boolean }): React.JSX.Element {
  const { t } = useI18n();
  const localized = localizeProviderError(error) ?? {
    textKey: 'providerErrors.fallback.text' as MessageKey,
    actionKey: 'providerErrors.fallback.action' as MessageKey,
    doc: PROVIDER_DOC_ANCHOR,
  };
  const text = localized.code
    ? t(localized.textKey, { code: localized.code })
    : t(localized.textKey);
  return (
    <div
      className={
        ok
          ? 'mk-provider-card__test-msg mk-provider-card__test-msg--muted'
          : 'mk-provider-card__test-msg'
      }
      role={ok ? undefined : 'alert'}
    >
      <p className="mk-provider-card__test-line">
        <strong>{text}</strong>
      </p>
      <p className="mk-provider-card__test-line">{t(localized.actionKey)}</p>
      <p className="mk-provider-card__test-line mk-provider-card__test-line--meta">
        <code>{error.code}</code>
        {ok ? ` · ${error.message}` : null}
        {' · '}
        <code>{localized.doc}</code>
      </p>
    </div>
  );
}
