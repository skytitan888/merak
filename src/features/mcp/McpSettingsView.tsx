// SPDX-License-Identifier: MIT

/**
 * MCP 设置主视图（E5S4）：server 列表的五态组装层（loading/error/empty/ready + 动作反馈）。
 * 结构对齐 ChatView 的全屏三段式：header（导航+全局动作）/ 滚动列表 / 无 footer。
 * 失败隔离：单卡连接失败只在该卡片与 actionError toast 呈现，不阻塞其它卡片操作。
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
import type { McpServerView } from '../../lib/ipc';
import { ServerCard } from './ServerCard';
import { ServerFormModal } from './ServerFormModal';
import { useMcpServers } from './useMcpServers';
import './mcp.css';

interface SuccessToast {
  key: number;
  text: string;
}

export function McpSettingsView(): React.JSX.Element {
  const { t } = useI18n();
  const {
    servers,
    state,
    error,
    busyId,
    busyAll,
    actionError,
    clearActionError,
    refresh,
    connect,
    disconnect,
    connectAll,
    remove,
  } = useMcpServers();

  const [formOpen, setFormOpen] = useState(false);
  const [editing, setEditing] = useState<McpServerView | undefined>(undefined);
  const [deleteTarget, setDeleteTarget] = useState<McpServerView | undefined>(undefined);
  const [success, setSuccess] = useState<SuccessToast | null>(null);

  // 成功 toast 自动消失；key 变化即重新计时（连续动作不会吞掉新提示）。
  useEffect(() => {
    if (!success) return;
    const timer = window.setTimeout(() => setSuccess(null), 3500);
    return () => window.clearTimeout(timer);
  }, [success]);

  const openCreate = (): void => {
    setEditing(undefined);
    setFormOpen(true);
  };

  const openEdit = (server: McpServerView): void => {
    setEditing(server);
    setFormOpen(true);
  };

  const handleSaved = (): void => {
    setSuccess({
      key: Date.now(),
      text: editing
        ? t('mcp.settings.toast.saved', { id: editing.id })
        : t('mcp.settings.toast.created'),
    });
    void refresh();
  };

  const handleConnectAll = (): void => {
    void connectAll().then((ok) => {
      if (ok) setSuccess({ key: Date.now(), text: t('mcp.settings.toast.connectAll') });
    });
  };

  const handleConfirmDelete = (): void => {
    if (!deleteTarget) return;
    const target = deleteTarget;
    void remove(target.id).then((ok) => {
      if (ok) {
        setSuccess({ key: Date.now(), text: t('mcp.settings.toast.deleted', { id: target.id }) });
        setDeleteTarget(undefined);
      }
    });
  };

  return (
    <section className="mk-mcp" aria-label={t('mcp.settings.ariaLabel')}>
      <header className="mk-mcp__header">
        <div className="mk-mcp__heading">
          <h1 className="mk-mcp__title">{t('mcp.settings.title')}</h1>
          <p className="mk-mcp__subtitle">{t('mcp.settings.subtitle')}</p>
        </div>
        <div className="mk-mcp__header-actions">
          <Button
            variant="secondary"
            onClick={handleConnectAll}
            disabled={state !== 'ready' || servers.length === 0 || busyAll || busyId !== null}
            loading={busyAll}
            loadingLabel={t('mcp.settings.connectingAll')}
          >
            {t('mcp.settings.connectAll')}
          </Button>
          <Button variant="primary" onClick={openCreate} disabled={busyAll || busyId !== null}>
            {t('mcp.settings.addServer')}
          </Button>
        </div>
      </header>

      <div className="mk-mcp__body">
        {state === 'loading' ? (
          <div
            className="mk-mcp__skeletons"
            aria-busy="true"
            aria-label={t('mcp.settings.loadingList')}
          >
            <Skeleton width="100%" height={120} />
            <Skeleton width="100%" height={120} />
          </div>
        ) : state === 'error' ? (
          <ErrorState
            message={t('mcp.settings.loadError')}
            {...(error ? { diagnostic: error } : {})}
            onRetry={() => void refresh()}
          />
        ) : servers.length === 0 ? (
          <EmptyState
            title={t('mcp.settings.empty.title')}
            description={t('mcp.settings.empty.description')}
            action={
              <Button size="sm" onClick={openCreate}>
                {t('mcp.settings.empty.action')}
              </Button>
            }
          />
        ) : (
          <div className="mk-mcp__list">
            {servers.map((server) => (
              <ServerCard
                key={server.id}
                server={server}
                busy={busyId === server.id}
                onConnect={(id) => void connect(id)}
                onDisconnect={(id) => void disconnect(id)}
                onEdit={openEdit}
                onDelete={(id) => {
                  const target = servers.find((s) => s.id === id);
                  if (target) setDeleteTarget(target);
                }}
              />
            ))}
          </div>
        )}
      </div>

      <ServerFormModal
        open={formOpen}
        {...(editing ? { existing: editing } : {})}
        onClose={() => setFormOpen(false)}
        onSaved={handleSaved}
      />

      <Modal
        open={deleteTarget !== undefined}
        onClose={() => setDeleteTarget(undefined)}
        title={t('mcp.settings.deleteModal.title')}
        footer={
          <>
            <Button variant="tertiary" onClick={() => setDeleteTarget(undefined)}>
              {t('common.cancel')}
            </Button>
            <Button
              variant="danger"
              onClick={handleConfirmDelete}
              loading={busyId === deleteTarget?.id}
              loadingLabel={t('mcp.settings.deleteModal.deleting')}
            >
              {t('mcp.settings.deleteModal.confirm')}
            </Button>
          </>
        }
      >
        <p className="mk-mcp__delete-text">
          {t('mcp.settings.deleteModal.textPrefix')}
          <code>{deleteTarget?.id}</code>
          {t('mcp.settings.deleteModal.textSuffix')}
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
