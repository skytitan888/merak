// SPDX-License-Identifier: MIT

/**
 * 单个 MCP server 卡片（E5S4）：状态徽章 + 连接操作 + 工具数 + 可展开工具列表。
 * 状态颜色不单独承载信息：Badge 同时带文案；故障隔离下每张卡片独立展示，不互相影响。
 */
import { useState } from 'react';

import { Badge, Button, SkeletonText } from '../../components/ui';
import type { BadgeTone } from '../../components/ui';
import { useI18n, type MessageKey } from '../../lib/i18n';
import { ipc, isTauriRuntime } from '../../lib/ipc';
import type { McpServerStatus, McpServerView, McpTool } from '../../lib/ipc';
import { ToolInvokePanel } from './ToolInvokePanel';

interface ServerCardProps {
  server: McpServerView;
  busy: boolean;
  onConnect: (id: string) => void;
  onDisconnect: (id: string) => void;
  onEdit: (server: McpServerView) => void;
  onDelete: (id: string) => void;
}

const STATUS_TONE: Record<McpServerStatus, BadgeTone> = {
  configured: 'neutral',
  connecting: 'info',
  connected: 'success',
  failed: 'danger',
  disconnected: 'warning',
};

const STATUS_LABEL: Record<McpServerStatus, MessageKey> = {
  configured: 'mcp.card.status.configured',
  connecting: 'mcp.card.status.connecting',
  connected: 'mcp.card.status.connected',
  failed: 'mcp.card.status.failed',
  disconnected: 'mcp.card.status.disconnected',
};

export function ServerCard({
  server,
  busy,
  onConnect,
  onDisconnect,
  onEdit,
  onDelete,
}: ServerCardProps): React.JSX.Element {
  const { t } = useI18n();
  const [expanded, setExpanded] = useState(false);
  const [tools, setTools] = useState<McpTool[] | null>(null);
  const [toolsLoading, setToolsLoading] = useState(false);
  const [toolsError, setToolsError] = useState<string | null>(null);

  const isConnected = server.status === 'connected';
  const canConnect =
    !busy &&
    (server.status === 'configured' ||
      server.status === 'failed' ||
      server.status === 'disconnected');

  const toggleTools = (): void => {
    const next = !expanded;
    setExpanded(next);
    if (next && tools === null && isTauriRuntime()) {
      setToolsLoading(true);
      setToolsError(null);
      ipc
        .listMcpTools(server.id)
        .then((list) => setTools(list))
        .catch((e: unknown) => {
          const appError = e as { message?: string };
          setToolsError(appError.message ?? t('mcp.card.toolsLoadError'));
        })
        .finally(() => setToolsLoading(false));
    }
  };

  return (
    <article className="mk-mcp-card">
      <div className="mk-mcp-card__head">
        <div className="mk-mcp-card__title-wrap">
          <h3 className="mk-mcp-card__title">{server.displayName}</h3>
          <Badge tone={STATUS_TONE[server.status]} dot>
            {t(STATUS_LABEL[server.status])}
          </Badge>
        </div>
        <div className="mk-mcp-card__actions">
          {isConnected ? (
            <Button
              size="sm"
              variant="secondary"
              disabled={busy}
              onClick={() => onDisconnect(server.id)}
            >
              {t('mcp.card.disconnect')}
            </Button>
          ) : (
            <Button
              size="sm"
              variant="primary"
              disabled={!canConnect}
              loading={busy}
              loadingLabel={t('mcp.card.working')}
              onClick={() => onConnect(server.id)}
            >
              {t('mcp.card.connect')}
            </Button>
          )}
          <Button size="sm" variant="tertiary" disabled={busy} onClick={() => onEdit(server)}>
            {t('mcp.card.edit')}
          </Button>
          <Button size="sm" variant="danger" disabled={busy} onClick={() => onDelete(server.id)}>
            {t('mcp.card.delete')}
          </Button>
        </div>
      </div>

      <dl className="mk-mcp-card__meta">
        <div>
          <dt>{t('mcp.card.fieldId')}</dt>
          <dd>
            <code>{server.id}</code>
          </dd>
        </div>
        <div>
          <dt>{t('mcp.card.fieldCommand')}</dt>
          <dd>
            <code>{[server.command, ...server.args].join(' ')}</code>
          </dd>
        </div>
        <div>
          <dt>{t('mcp.card.fieldToolCount')}</dt>
          <dd>{server.toolCount}</dd>
        </div>
        {server.secretEnvKeys.length > 0 ? (
          <div>
            <dt>{t('mcp.card.fieldSecretEnv')}</dt>
            <dd>{server.secretEnvKeys.join(', ')}</dd>
          </div>
        ) : null}
      </dl>

      {isConnected ? (
        <button
          type="button"
          className="mk-mcp-card__toggle"
          onClick={toggleTools}
          aria-expanded={expanded}
        >
          {expanded ? t('mcp.card.collapseTools') : t('mcp.card.expandTools')}
        </button>
      ) : null}

      {expanded && isConnected ? (
        <div className="mk-mcp-card__tools">
          {toolsLoading ? (
            <SkeletonText lines={2} />
          ) : toolsError ? (
            <p className="mk-mcp-card__tools-error" role="alert">
              {toolsError}
            </p>
          ) : tools && tools.length > 0 ? (
            <ul className="mk-mcp-tools">
              {tools.map((tool) => (
                <li key={`${tool.serverId}:${tool.name}`} className="mk-mcp-tools__item">
                  <code className="mk-mcp-tools__name">{tool.name}</code>
                  {tool.description ? (
                    <p className="mk-mcp-tools__desc">{tool.description}</p>
                  ) : (
                    <p className="mk-mcp-tools__desc mk-mcp-tools__desc--muted">
                      {t('mcp.card.noDescription')}
                    </p>
                  )}
                  <ToolInvokePanel serverId={server.id} tool={tool} />
                </li>
              ))}
            </ul>
          ) : (
            <p className="mk-mcp-card__tools-error">{t('mcp.card.noTools')}</p>
          )}
        </div>
      ) : null}
    </article>
  );
}
