// SPDX-License-Identifier: MIT

/**
 * Provider 设置主视图（E4S2）：provider 列表的五态组装层（loading/error/empty/ready + 动作反馈）。
 * 结构对齐 McpSettingsView 的全屏三段式：header（导航+全局动作）/ 滚动列表 / 无 footer。
 * 密钥只通过表单写入保险库，列表与日志均不出现明文。
 */
import { useEffect, useState } from 'react';

import {
  Button,
  EmptyState,
  ErrorState,
  Modal,
  Skeleton,
  Toast,
  ToastViewport,
} from '../../components/ui';
import type { ProviderInfo } from '../../lib/ipc';
import { ProviderCard } from './ProviderCard';
import { ProviderFormModal } from './ProviderFormModal';
import { useProviders } from './useProviders';
import './providers.css';

interface SuccessToast {
  key: number;
  text: string;
}

export function ProviderSettingsView(): React.JSX.Element {
  const {
    providers,
    state,
    error,
    activeProviderId,
    activeSwitching,
    busyId,
    busyAll,
    actionError,
    clearActionError,
    refresh,
    remove,
    setActive,
    testConnection,
    listModels,
  } = useProviders();

  const [formOpen, setFormOpen] = useState(false);
  const [editing, setEditing] = useState<ProviderInfo | undefined>(undefined);
  const [deleteTarget, setDeleteTarget] = useState<ProviderInfo | undefined>(undefined);
  const [success, setSuccess] = useState<SuccessToast | null>(null);

  // 成功 toast 自动消失；key 变化即重新计时。
  useEffect(() => {
    if (!success) return;
    const timer = window.setTimeout(() => setSuccess(null), 3500);
    return () => window.clearTimeout(timer);
  }, [success]);

  const openCreate = (): void => {
    setEditing(undefined);
    setFormOpen(true);
  };

  const openEdit = (provider: ProviderInfo): void => {
    setEditing(provider);
    setFormOpen(true);
  };

  const handleSaved = (): void => {
    setSuccess({
      key: Date.now(),
      text: editing ? `已保存 ${editing.id}` : '已创建 provider',
    });
    void refresh();
  };

  const handleConfirmDelete = (): void => {
    if (!deleteTarget) return;
    const target = deleteTarget;
    void remove(target.id).then((ok) => {
      if (ok) {
        setSuccess({ key: Date.now(), text: `已删除 ${target.id}` });
        setDeleteTarget(undefined);
      }
    });
  };

  return (
    <section className="mk-provider" aria-label="模型 provider 设置">
      <header className="mk-provider__header">
        <div className="mk-provider__heading">
          <h1 className="mk-provider__title">模型 provider 设置</h1>
          <p className="mk-provider__subtitle">
            接入 OpenAI、Anthropic 或任意 OpenAI 兼容网关；API key
            仅存入系统保险库，不回显、不入日志。
          </p>
        </div>
        <div className="mk-provider__header-actions">
          <Button variant="primary" onClick={openCreate} disabled={busyAll || busyId !== null}>
            新增 provider
          </Button>
        </div>
      </header>

      <div className="mk-provider__body">
        {state === 'loading' ? (
          <div className="mk-provider__skeletons" aria-busy="true" aria-label="加载 provider 列表">
            <Skeleton width="100%" height={120} />
            <Skeleton width="100%" height={120} />
          </div>
        ) : state === 'error' ? (
          <ErrorState
            message="无法加载 provider 列表"
            {...(error ? { diagnostic: error } : {})}
            onRetry={() => void refresh()}
          />
        ) : providers.length === 0 ? (
          <EmptyState
            title="还没有模型 provider"
            description="新增一个 OpenAI 兼容端点（填入 base URL 与 API key），测试连接通过后即可在对话中使用真实模型。"
            action={
              <Button size="sm" onClick={openCreate}>
                新增第一个 provider
              </Button>
            }
          />
        ) : (
          <div className="mk-provider__list">
            {providers.map((provider) => (
              <ProviderCard
                key={provider.id}
                provider={provider}
                busy={busyId === provider.id || busyAll}
                isActive={activeProviderId === provider.id}
                activeSwitching={activeSwitching}
                onSetActive={setActive}
                onTest={testConnection}
                onListModels={listModels}
                onEdit={openEdit}
                onDelete={(id) => {
                  const target = providers.find((p) => p.id === id);
                  if (target) setDeleteTarget(target);
                }}
              />
            ))}
          </div>
        )}
      </div>

      <ProviderFormModal
        open={formOpen}
        {...(editing ? { existing: editing } : {})}
        onClose={() => setFormOpen(false)}
        onSaved={handleSaved}
      />

      <Modal
        open={deleteTarget !== undefined}
        onClose={() => setDeleteTarget(undefined)}
        title="删除 provider"
        footer={
          <>
            <Button variant="tertiary" onClick={() => setDeleteTarget(undefined)}>
              取消
            </Button>
            <Button
              variant="danger"
              onClick={handleConfirmDelete}
              loading={busyId === deleteTarget?.id}
              loadingLabel="删除中"
            >
              确认删除
            </Button>
          </>
        }
      >
        <p className="mk-provider__delete-text">
          将删除 <code>{deleteTarget?.id}</code> 的配置，关联的保险库密钥一并清除。此操作不可撤销。
        </p>
      </Modal>

      <ToastViewport>
        {actionError ? (
          <Toast tone="danger" onClose={clearActionError}>
            {actionError}
          </Toast>
        ) : null}
        {success ? <Toast tone="success">{success.text}</Toast> : null}
      </ToastViewport>
    </section>
  );
}
