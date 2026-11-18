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
    setSuccess({ key: Date.now(), text: editing ? `已保存 ${editing.id}` : '已创建 MCP server' });
    void refresh();
  };

  const handleConnectAll = (): void => {
    void connectAll().then((ok) => {
      if (ok) setSuccess({ key: Date.now(), text: '已发起全部 server 连接' });
    });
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
    <section className="mk-mcp" aria-label="MCP 设置">
      <header className="mk-mcp__header">
        <div className="mk-mcp__heading">
          <a className="mk-mcp__nav" href="#/">
            ← 返回对话
          </a>
          <h1 className="mk-mcp__title">MCP server 设置</h1>
          <p className="mk-mcp__subtitle">
            管理本地 Model Context Protocol server；子进程崩溃自动隔离并按退避重连。
          </p>
        </div>
        <div className="mk-mcp__header-actions">
          <Button
            variant="secondary"
            onClick={handleConnectAll}
            disabled={state !== 'ready' || servers.length === 0 || busyAll || busyId !== null}
            loading={busyAll}
            loadingLabel="连接中"
          >
            全部连接
          </Button>
          <Button variant="primary" onClick={openCreate} disabled={busyAll || busyId !== null}>
            新增 server
          </Button>
        </div>
      </header>

      <div className="mk-mcp__body">
        {state === 'loading' ? (
          <div className="mk-mcp__skeletons" aria-busy="true" aria-label="加载 server 列表">
            <Skeleton width="100%" height={120} />
            <Skeleton width="100%" height={120} />
          </div>
        ) : state === 'error' ? (
          <ErrorState
            message="无法加载 MCP server 列表"
            {...(error ? { diagnostic: error } : {})}
            onRetry={() => void refresh()}
          />
        ) : servers.length === 0 ? (
          <EmptyState
            title="还没有 MCP server"
            description="新增一个本地 server（例如 uvx mcp-server-fetch），连接后即可在对话中调用它的工具。"
            action={
              <Button size="sm" onClick={openCreate}>
                新增第一个 server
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
        title="删除 MCP server"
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
        <p className="mk-mcp__delete-text">
          将删除 <code>{deleteTarget?.id}</code>{' '}
          的配置并断开其子进程，关联的保险库密钥一并清除。此操作不可撤销。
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
