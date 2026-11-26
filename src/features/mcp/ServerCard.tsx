// SPDX-License-Identifier: MIT

/**
 * 单个 MCP server 卡片（E5S4）：状态徽章 + 连接操作 + 工具数 + 可展开工具列表。
 * 状态颜色不单独承载信息：Badge 同时带文案；故障隔离下每张卡片独立展示，不互相影响。
 */
import { useState } from 'react';

import { Badge, Button, SkeletonText } from '../../components/ui';
import type { BadgeTone } from '../../components/ui';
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

const STATUS_LABEL: Record<McpServerStatus, string> = {
  configured: '已配置',
  connecting: '连接中',
  connected: '已连接',
  failed: '失败',
  disconnected: '已断开',
};

export function ServerCard({
  server,
  busy,
  onConnect,
  onDisconnect,
  onEdit,
  onDelete,
}: ServerCardProps): React.JSX.Element {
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
          setToolsError(appError.message ?? '工具列表加载失败');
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
            {STATUS_LABEL[server.status]}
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
              断开
            </Button>
          ) : (
            <Button
              size="sm"
              variant="primary"
              disabled={!canConnect}
              loading={busy}
              loadingLabel="处理中"
              onClick={() => onConnect(server.id)}
            >
              连接
            </Button>
          )}
          <Button size="sm" variant="tertiary" disabled={busy} onClick={() => onEdit(server)}>
            编辑
          </Button>
          <Button size="sm" variant="danger" disabled={busy} onClick={() => onDelete(server.id)}>
            删除
          </Button>
        </div>
      </div>

      <dl className="mk-mcp-card__meta">
        <div>
          <dt>ID</dt>
          <dd>
            <code>{server.id}</code>
          </dd>
        </div>
        <div>
          <dt>命令</dt>
          <dd>
            <code>{[server.command, ...server.args].join(' ')}</code>
          </dd>
        </div>
        <div>
          <dt>工具数</dt>
          <dd>{server.toolCount}</dd>
        </div>
        {server.secretEnvKeys.length > 0 ? (
          <div>
            <dt>密钥变量</dt>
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
          {expanded ? '收起工具列表' : '查看工具列表'}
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
                    <p className="mk-mcp-tools__desc mk-mcp-tools__desc--muted">无描述</p>
                  )}
                  <ToolInvokePanel serverId={server.id} tool={tool} />
                </li>
              ))}
            </ul>
          ) : (
            <p className="mk-mcp-card__tools-error">该 server 未暴露工具</p>
          )}
        </div>
      ) : null}
    </article>
  );
}
