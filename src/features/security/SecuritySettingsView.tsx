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
import { useI18n } from '../../lib/i18n';
import type { MessageKey } from '../../lib/i18n';
import type { AuditAction, AuditEvent, PolicyDecision } from '../../lib/ipc';
import { useAuditChain } from './useAuditChain';
import './security.css';

// 审计动作线值 → 展示标签 key。线值（config_update 等）与后端枚举严格对齐、不翻译；
// payment/send_message/delete/commit 与 MCP 审批动作同义，复用 approval.action.* 既有 key。
const ACTION_LABELS: Record<AuditAction, MessageKey> = {
  config_update: 'security.action.config_update',
  provider_connect: 'security.action.provider_connect',
  message_send: 'security.action.message_send',
  tool_call: 'security.action.tool_call',
  payment: 'approval.action.payment',
  send_message: 'approval.action.send_message',
  delete: 'approval.action.delete',
  commit: 'approval.action.commit',
};

const DECISION_LABELS: Record<PolicyDecision, MessageKey> = {
  allow: 'security.decision.allow',
  ask: 'security.decision.ask',
  deny: 'security.decision.deny',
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
  const { t } = useI18n();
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
          {t('security.title')}
        </h2>
        <p className="mk-security__subtitle">
          {t('security.subtitle1')}
          {t('security.subtitle2')}
        </p>
      </header>

      <div className="mk-security__controls">
        <Select
          label={t('security.selectLabel')}
          placeholder={
            sessions.length === 0
              ? t('security.placeholderNoSession')
              : t('security.placeholderSelect')
          }
          options={sessionOptions}
          value={selectedSessionId}
          disabled={sessions.length === 0}
          onChange={(event) => selectSession(event.target.value)}
        />
        <div className="mk-security__export">
          <Input
            label={t('security.exportPathLabel')}
            placeholder={t('security.exportPathPlaceholder')}
            value={exportPath}
            onChange={(event) => setExportPath(event.target.value)}
          />
          <Button
            variant="primary"
            onClick={handleExport}
            loading={exportBusy}
            loadingLabel={t('security.exporting')}
            disabled={selectedSessionId === ''}
          >
            {t('security.exportButton')}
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
          {t('security.exportSuccess', { count: lastExport.count, path: lastExport.path })}
        </p>
      ) : null}

      <div className="mk-security__body">
        {state === 'loading' ? (
          <div
            className="mk-security__skeleton"
            aria-busy="true"
            aria-label={t('security.skeletonAria')}
          >
            <SkeletonText lines={6} />
          </div>
        ) : state === 'error' ? (
          <ErrorState
            title={t('security.loadErrorTitle')}
            message={error ?? t('security.unknownError')}
            {...(error ? { diagnostic: error } : {})}
            onRetry={() => selectSession(selectedSessionId)}
          />
        ) : sessions.length === 0 ? (
          <EmptyState
            title={t('security.emptyNoSessionTitle')}
            description={t('security.emptyNoSessionDesc')}
          />
        ) : chain.length === 0 ? (
          <EmptyState
            title={t('security.emptyNoRecordTitle')}
            description={t('security.emptyNoRecordDesc')}
          />
        ) : (
          <ol className="mk-security__chain" aria-label={t('security.chainAria')}>
            {chain.map((event) => (
              <AuditChainRow key={event.id} event={event} t={t} />
            ))}
          </ol>
        )}
      </div>
    </section>
  );
}

function AuditChainRow({
  event,
  t,
}: {
  event: AuditEvent;
  t: ReturnType<typeof useI18n>['t'];
}): React.JSX.Element {
  return (
    <li className="mk-security__row">
      <div className="mk-security__row-head">
        <span className="mk-security__row-time">{formatTs(event.ts)}</span>
        <Badge tone="accent">
          {ACTION_LABELS[event.action] ? t(ACTION_LABELS[event.action]) : event.action}
        </Badge>
        <Badge tone={DECISION_TONES[event.decision]} dot>
          {t(DECISION_LABELS[event.decision])}
        </Badge>
      </div>
      <dl className="mk-security__row-detail">
        <div className="mk-security__detail-item">
          <dt>{t('security.fieldTarget')}</dt>
          <dd className="mk-security__mono">{event.target || '—'}</dd>
        </div>
        <div className="mk-security__detail-item">
          <dt>{t('security.fieldResult')}</dt>
          <dd className="mk-security__mono">{event.result || '—'}</dd>
        </div>
        {event.checkpointId ? (
          <div className="mk-security__detail-item">
            <dt>{t('security.fieldCheckpoint')}</dt>
            <dd className="mk-security__mono">{event.checkpointId}</dd>
          </div>
        ) : null}
      </dl>
    </li>
  );
}
