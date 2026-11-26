// SPDX-License-Identifier: MIT

/**
 * 权限与安全设置视图（M1S19，F10 补全）：任务级审计链查询与 JSONL 导出。
 *
 * 数据全部来自 useAuditChain：会话下拉选任务，动作链按后端因果正序（ts ASC）展示
 * 时间/动作/对象/审批裁决/结果全字段；导出走"路径输入"模式（离线零依赖，不引 dialog 插件）。
 * 五态：loading 骨架 / error 可重试 / 无会话空态 / 有会话但无动作空态 / ready 列表。
 */
import { useMemo, useState } from 'react';

import {
  Badge,
  Button,
  EmptyState,
  ErrorState,
  Input,
  Select,
  SkeletonText,
} from '../../components/ui';
import type { BadgeTone } from '../../components/ui';
import type { AuditAction, AuditEvent, PolicyDecision } from '../../lib/ipc';
import { useAuditChain } from './useAuditChain';
import './security.css';

const ACTION_LABELS: Record<AuditAction, string> = {
  config_update: '配置更新',
  provider_connect: '提供商连接',
  message_send: '消息发送',
  tool_call: '工具调用',
  payment: '付款',
  send_message: '发送消息',
  delete: '删除',
  commit: '提交',
};

const DECISION_LABELS: Record<PolicyDecision, string> = {
  allow: '允许',
  ask: '待审批',
  deny: '拒绝',
};

const DECISION_TONES: Record<PolicyDecision, BadgeTone> = {
  allow: 'success',
  ask: 'warning',
  deny: 'danger',
};

function formatTs(ts: number | null): string {
  if (ts === null) return '—';
  const date = new Date(ts);
  if (Number.isNaN(date.getTime())) return '—';
  return date.toLocaleString('zh-CN', { hour12: false });
}

export function SecuritySettingsView(): React.JSX.Element {
  const {
    sessions,
    selectedSessionId,
    selectSession,
    chain,
    state,
    error,
    exportBusy,
    exportError,
    clearExportError,
    lastExport,
    exportChain,
  } = useAuditChain();

  const [exportPath, setExportPath] = useState('');

  const sessionOptions = useMemo(
    () => sessions.map((session) => ({ value: session.id, label: session.title })),
    [sessions]
  );

  const handleExport = (): void => {
    clearExportError();
    void exportChain(exportPath);
  };

  return (
    <section className="mk-security" aria-labelledby="mk-security-title">
      <header className="mk-security__header">
        <h2 id="mk-security-title" className="mk-security__title">
          任务审计链
        </h2>
        <p className="mk-security__subtitle">
          按会话查看一次任务从触发到收尾的完整动作链（含人工审批裁决与执行结果），可导出 JSONL
          归档。
        </p>
      </header>

      <div className="mk-security__controls">
        <Select
          label="选择会话（任务）"
          placeholder={sessions.length === 0 ? '暂无会话' : '请选择会话'}
          options={sessionOptions}
          value={selectedSessionId}
          disabled={sessions.length === 0}
          onChange={(event) => selectSession(event.target.value)}
        />
        <div className="mk-security__export">
          <Input
            label="JSONL 导出路径"
            placeholder="例如 C:\\merak-audit\\task.jsonl"
            value={exportPath}
            onChange={(event) => setExportPath(event.target.value)}
          />
          <Button
            variant="primary"
            onClick={handleExport}
            loading={exportBusy}
            loadingLabel="导出中…"
            disabled={selectedSessionId === ''}
          >
            导出动作链
          </Button>
        </div>
      </div>

      {exportError ? (
        <p className="mk-security__export-error" role="alert">
          {exportError}
        </p>
      ) : null}
      {lastExport ? (
        <p className="mk-security__export-ok" role="status">
          已导出 {lastExport.count} 条记录到 {lastExport.path}
        </p>
      ) : null}

      <div className="mk-security__body">
        {state === 'loading' ? (
          <div className="mk-security__skeleton" aria-busy="true" aria-label="加载审计链">
            <SkeletonText lines={6} />
          </div>
        ) : state === 'error' ? (
          <ErrorState
            title="审计链加载失败"
            message={error ?? '未知错误'}
            {...(error ? { diagnostic: error } : {})}
            onRetry={() => selectSession(selectedSessionId)}
          />
        ) : sessions.length === 0 ? (
          <EmptyState
            title="暂无会话"
            description="创建会话并产生工具调用后，这里会出现可追溯的任务审计链。"
          />
        ) : chain.length === 0 ? (
          <EmptyState
            title="该会话暂无审计记录"
            description="会话中的工具调用、审批与结果动作会在执行时实时记录到这里。"
          />
        ) : (
          <ol className="mk-security__chain" aria-label="任务动作链（时间正序）">
            {chain.map((event) => (
              <AuditChainRow key={event.id} event={event} />
            ))}
          </ol>
        )}
      </div>
    </section>
  );
}

function AuditChainRow({ event }: { event: AuditEvent }): React.JSX.Element {
  return (
    <li className="mk-security__row">
      <div className="mk-security__row-head">
        <span className="mk-security__row-time">{formatTs(event.ts)}</span>
        <Badge tone="accent">{ACTION_LABELS[event.action] ?? event.action}</Badge>
        <Badge tone={DECISION_TONES[event.decision]} dot>
          {DECISION_LABELS[event.decision] ?? event.decision}
        </Badge>
      </div>
      <dl className="mk-security__row-detail">
        <div className="mk-security__detail-item">
          <dt>对象</dt>
          <dd className="mk-security__mono">{event.target || '—'}</dd>
        </div>
        <div className="mk-security__detail-item">
          <dt>结果</dt>
          <dd className="mk-security__mono">{event.result || '—'}</dd>
        </div>
        {event.checkpointId ? (
          <div className="mk-security__detail-item">
            <dt>检查点</dt>
            <dd className="mk-security__mono">{event.checkpointId}</dd>
          </div>
        ) : null}
      </dl>
    </li>
  );
}
