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
import { useI18n } from '../../lib/i18n';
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
  const { t } = useI18n();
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
      text: editing
        ? t('providers.settings.toast.saved', { id: editing.id })
        : t('providers.settings.toast.created'),
    });
    void refresh();
  };

  const handleConfirmDelete = (): void => {
    if (!deleteTarget) return;
    const target = deleteTarget;
    void remove(target.id).then((ok) => {
      if (ok) {
        setSuccess({
          key: Date.now(),
          text: t('providers.settings.toast.deleted', { id: target.id }),
        });
        setDeleteTarget(undefined);
      }
    });
  };

  return (
    <section className="mk-provider" aria-label={t('providers.settings.ariaLabel')}>
      <header className="mk-provider__header">
        <div className="mk-provider__heading">
          <h1 className="mk-provider__title">{t('providers.settings.title')}</h1>
          <p className="mk-provider__subtitle">{t('providers.settings.subtitle')}</p>
        </div>
        <div className="mk-provider__header-actions">
          <Button variant="primary" onClick={openCreate} disabled={busyAll || busyId !== null}>
            {t('providers.settings.add')}
          </Button>
        </div>
      </header>

      <div className="mk-provider__body">
        {state === 'loading' ? (
          <div
            className="mk-provider__skeletons"
            aria-busy="true"
            aria-label={t('providers.settings.loadingList')}
          >
            <Skeleton width="100%" height={120} />
            <Skeleton width="100%" height={120} />
          </div>
        ) : state === 'error' ? (
          <ErrorState
            message={t('providers.settings.loadError')}
            {...(error ? { diagnostic: error } : {})}
            onRetry={() => void refresh()}
          />
        ) : providers.length === 0 ? (
          <EmptyState
            title={t('providers.settings.empty.title')}
            description={t('providers.settings.empty.description')}
            action={
              <Button size="sm" onClick={openCreate}>
                {t('providers.settings.empty.action')}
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
        title={t('providers.settings.deleteModal.title')}
        footer={
          <>
            <Button variant="tertiary" onClick={() => setDeleteTarget(undefined)}>
              {t('common.cancel')}
            </Button>
            <Button
              variant="danger"
              onClick={handleConfirmDelete}
              loading={busyId === deleteTarget?.id}
              loadingLabel={t('providers.settings.deleteModal.deleting')}
            >
              {t('providers.settings.deleteModal.confirm')}
            </Button>
          </>
        }
      >
        <p className="mk-provider__delete-text">
          {t('providers.settings.deleteModal.textPrefix')}
          <code>{deleteTarget?.id}</code>
          {t('providers.settings.deleteModal.textSuffix')}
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
