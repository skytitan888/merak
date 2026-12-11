// SPDX-License-Identifier: MIT

/**
 * 多 agent 看板主面板（M2S10）。
 *
 * 消费 useBoard 的事件驱动投影：board:status 整包快照经 seq 守门渲染，缺口自动对账，
 * 对账状态可观测并提供手动重试。run 列表用定高 VirtualList 承载千级更新不掉帧；
 * 计数摘要与列表共享 COUNT_FIELDS 单一来源。颜色不单独表义（Badge 带文案），
 * 列表区是 aria-live region，状态变化读屏可播报。
 *
 * 状态单一来源：本组件只调用一次 useBoard，结果经 props 下传给子区块，避免子组件各自
 * 调 hook 产生彼此隔离的 reducer 实例（hook 状态不跨组件共享）。
 */
import { Badge, Button, EmptyState, VirtualList } from '../../components/ui';
import type { BoardRun, BoardSnapshot } from '../../lib/ipc';
import { useI18n } from '../../lib/i18n';
import { AgentCard } from './AgentCard';
import { COUNT_FIELDS } from './runStatus';
import type { ReconcileStatus } from './useBoard';
import { useBoard } from './useBoard';
import './board.css';

/** 虚拟列表行高（px），须与 .mk-board__virtual-item 的 CSS 高度保持一致。 */
const RUN_ROW_HEIGHT = 108;

interface ReconcileBannerProps {
  reconcileStatus: ReconcileStatus;
  onReconcile: () => void;
}

function ReconcileBanner({
  reconcileStatus,
  onReconcile,
}: ReconcileBannerProps): React.JSX.Element | null {
  const { t } = useI18n();
  if (reconcileStatus === 'idle') return null;

  const tone = reconcileStatus === 'failed' ? 'warning' : 'info';
  return (
    <div className="mk-board__reconcile" role="status" data-status={reconcileStatus}>
      <Badge tone={tone}>
        {reconcileStatus === 'reconciling'
          ? t('board.reconcile.reconciling')
          : reconcileStatus === 'reconciled'
            ? t('board.reconcile.reconciled')
            : t('board.reconcile.failed')}
      </Badge>
      {reconcileStatus === 'failed' ? (
        <Button size="sm" variant="ghost" onClick={onReconcile}>
          {t('board.reconcile.action')}
        </Button>
      ) : null}
    </div>
  );
}

interface CountsStripProps {
  snapshot: BoardSnapshot;
}

function CountsStrip({ snapshot }: CountsStripProps): React.JSX.Element {
  const { t } = useI18n();
  const { counts } = snapshot;

  return (
    <ul className="mk-board__counts">
      {COUNT_FIELDS.map(({ field, labelKey }) => (
        <li key={field} className="mk-board__count">
          <span className="mk-board__count-label">{t(labelKey)}</span>
          <span className="mk-board__count-value" data-field={field}>
            {counts[field]}
          </span>
        </li>
      ))}
    </ul>
  );
}

export function BoardPanel(): React.JSX.Element {
  const { t } = useI18n();
  const { state, reconcileStatus, reconcile } = useBoard();
  const snapshot = state.snapshot;
  const runs = snapshot?.runs ?? [];
  const hasRuns = runs.length > 0;

  return (
    <section className="mk-board" aria-label={t('board.title')}>
      <header className="mk-board__header">
        <div className="mk-board__heading">
          <h2 className="mk-board__title">{t('board.title')}</h2>
          {snapshot ? (
            <span className="mk-board__seq">{t('board.seqLabel', { seq: snapshot.seq })}</span>
          ) : null}
        </div>
        <p className="mk-board__subtitle">{t('board.subtitle')}</p>
      </header>

      <ReconcileBanner reconcileStatus={reconcileStatus} onReconcile={() => void reconcile()} />

      {!hasRuns ? (
        <EmptyState
          className="mk-board__empty"
          title={t('board.empty.title')}
          description={t('board.empty.description')}
        />
      ) : snapshot ? (
        <>
          <CountsStrip snapshot={snapshot} />
          <div className="mk-board__summary">
            <span>{t('board.summary.total', { total: snapshot.total })}</span>
            {snapshot.allTerminal ? (
              <Badge tone="success">{t('board.summary.allTerminal')}</Badge>
            ) : null}
          </div>
          <div
            className="mk-board__list-region"
            role="log"
            aria-live="polite"
            aria-label={t('board.liveRegion')}
          >
            <VirtualList<BoardRun>
              className="mk-board__virtual-list"
              items={runs}
              itemHeight={RUN_ROW_HEIGHT}
              getItemKey={(run) => run.runId}
              ariaLabel={t('board.listAria')}
              renderItem={(run) => (
                <div className="mk-board__virtual-item">
                  <AgentCard run={run} />
                </div>
              )}
            />
          </div>
        </>
      ) : null}
    </section>
  );
}
