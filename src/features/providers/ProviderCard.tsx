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
import type {
  AppError,
  ConnectionTestResult,
  ProviderInfo,
  ProviderKind,
  ProviderModel,
} from '../../lib/ipc';
import { localizeProviderError } from './providerErrors';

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

const KIND_LABEL: Record<ProviderKind, string> = {
  openai: 'OpenAI',
  anthropic: 'Anthropic',
  openai_compatible: 'OpenAI 兼容',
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
          setModelsError('模型列表加载失败');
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
          <Badge tone={KIND_TONE[provider.kind]}>{KIND_LABEL[provider.kind]}</Badge>
          <Badge tone={provider.hasSecret ? 'success' : 'warning'} dot>
            {provider.hasSecret ? '已存 key' : '无 key'}
          </Badge>
          {isActive ? (
            <Badge tone="accent" dot>
              当前对话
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
              loadingLabel="切换中"
              onClick={() => void onSetActive(null)}
            >
              切回 Mock
            </Button>
          ) : (
            <Button
              size="sm"
              variant="secondary"
              disabled={busy || activeSwitching}
              loading={activeSwitching}
              loadingLabel="切换中"
              onClick={() => void onSetActive(provider.id)}
            >
              设为当前
            </Button>
          )}
          <Button
            size="sm"
            variant="primary"
            onClick={handleTest}
            loading={testing}
            loadingLabel="测试中"
            disabled={busy}
          >
            测试连接
          </Button>
          <Button size="sm" variant="tertiary" disabled={busy} onClick={() => onEdit(provider)}>
            编辑
          </Button>
          <Button size="sm" variant="danger" disabled={busy} onClick={() => onDelete(provider.id)}>
            删除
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
            <code>{provider.baseUrl ?? '内置默认端点'}</code>
          </dd>
        </div>
      </dl>

      {test ? (
        <div className="mk-provider-card__test" role="status">
          {test.ok ? (
            <Badge tone="success">
              连接成功{typeof test.latencyMs === 'number' ? ` · ${test.latencyMs} ms` : ''}
            </Badge>
          ) : (
            <Badge tone="danger">连接失败</Badge>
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
        {showModels ? '收起模型列表' : '查看模型列表'}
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
            <p className="mk-provider-card__models-error">该端点未返回模型</p>
          )}
        </div>
      ) : null}
    </article>
  );
}

/** 连接自测错误的本地化呈现：中文说明 + 排查动作 + 文档锚点，并保留原始稳定码。 */
function ProviderTestError({ error, ok }: { error: AppError; ok: boolean }): React.JSX.Element {
  const localized = localizeProviderError(error) ?? {
    text: '操作失败，未识别的错误码。',
    action: '展开原始错误消息排查，或查阅文档 §21。',
    doc: 'docs/setup.md §21',
  };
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
        <strong>{localized.text}</strong>
      </p>
      <p className="mk-provider-card__test-line">{localized.action}</p>
      <p className="mk-provider-card__test-line mk-provider-card__test-line--meta">
        <code>{error.code}</code>
        {ok ? ` · ${error.message}` : null}
        {' · '}
        <code>{localized.doc}</code>
      </p>
    </div>
  );
}
