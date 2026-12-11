// SPDX-License-Identifier: MIT

/**
 * 单个 agent run 的看板卡片（M2S10）。
 *
 * 纯展示组件：数据来自 BoardSnapshot.runs，不直接订阅 IPC。状态用 Badge 文案+颜色
 * 双重表义（不只靠颜色），等待审批是与状态正交的布尔，单独再渲染一枚 warning Badge。
 * 技术标识符（agentId/runId）不翻译，用等宽字体呈现。
 */
import { Badge } from '../../components/ui';
import type { BoardRun } from '../../lib/ipc';
import { useI18n } from '../../lib/i18n';
import { formatBoardTime } from './formatBoardTime';
import { runStatusLabelKey, runStatusTone } from './runStatus';

export interface AgentCardProps {
  run: BoardRun;
}

export function AgentCard({ run }: AgentCardProps): React.JSX.Element {
  const { t, locale } = useI18n();
  const updated = formatBoardTime(run.updatedAt, locale);
  const isRunning = run.status === 'running';

  return (
    <article
      className="mk-board__card"
      data-status={run.status}
      data-waiting={run.waitingApproval ? 'true' : undefined}
      aria-label={`${t('board.run.agentLabel')} ${run.agentId}`}
    >
      <div className="mk-board__card-head">
        <Badge tone={runStatusTone(run.status)} dot={isRunning}>
          {t(runStatusLabelKey(run.status))}
        </Badge>
        {run.waitingApproval ? (
          <Badge tone="warning" dot>
            {t('board.approval.waiting')}
          </Badge>
        ) : null}
        <span className="mk-board__card-updated">
          {updated ? t('board.run.updatedAt', { time: updated }) : t('board.run.neverUpdated')}
        </span>
      </div>

      <dl className="mk-board__card-meta">
        <div className="mk-board__meta-row">
          <dt>{t('board.run.agentLabel')}</dt>
          <dd className="mk-board__mono" title={run.agentId}>
            {run.agentId}
          </dd>
        </div>
        <div className="mk-board__meta-row">
          <dt>{t('board.run.runLabel')}</dt>
          <dd className="mk-board__mono" title={run.runId}>
            {run.runId}
          </dd>
        </div>
      </dl>
    </article>
  );
}
