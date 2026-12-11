// SPDX-License-Identifier: MIT

/**
 * 单个 run 的 diff 审查与独立回滚面板（M2S11）。
 *
 * 挂在看板 AgentCard 内（可折叠），数据全部来自以 runId 为键的 useRunReview，
 * 因此两个并行 run 的审查面板彼此隔离：回滚 run A 只发带 runId A 的命令，
 * 后端双条件兜底，run B 的检查点/diff/工作树都不受影响。
 *
 * 安全（沿用 M1S12 E4S4 纪律）：unified diff 经 parseUnifiedDiff 结构化后以 React
 * 文本节点渲染（默认转义），不拼 HTML、不引 rehype-raw，diff 内脚本/标签无法执行。
 * 回滚走 Modal 二次确认，标题带 runId 防误操作到别的 run。
 */
import { useMemo, useState } from 'react';

import {
  Badge,
  Button,
  EmptyState,
  ErrorState,
  Input,
  Modal,
  SkeletonText,
} from '../../components/ui';
import { useI18n } from '../../lib/i18n';
import type { RunCheckpointSummary } from '../../lib/ipc';
import { parseUnifiedDiff, summarizeDiff, type DiffFile } from '../checkpoints/diffParser';
import { formatBoardTime } from './formatBoardTime';
import { useRunReview } from './useRunReview';

export interface RunReviewPanelProps {
  runId: string;
}

export function RunReviewPanel({ runId }: RunReviewPanelProps): React.JSX.Element {
  const { t, locale } = useI18n();
  const review = useRunReview(runId);

  const [newLabel, setNewLabel] = useState('');
  const [rollbackTarget, setRollbackTarget] = useState<RunCheckpointSummary | null>(null);

  const diffFiles = useMemo<DiffFile[]>(() => parseUnifiedDiff(review.diffText), [review.diffText]);
  const totals = useMemo(() => summarizeDiff(diffFiles), [diffFiles]);
  const selected = review.checkpoints.find((c) => c.id === review.selectedCheckpointId);

  const handleCreate = (): void => {
    void review.createCheckpoint(newLabel).then((ok) => {
      if (ok) setNewLabel('');
    });
  };

  const confirmRollback = (): void => {
    if (!rollbackTarget) return;
    const target = rollbackTarget;
    setRollbackTarget(null);
    void review.rollback(target.id);
  };

  if (review.state === 'loading') {
    return (
      <div className="mk-rr" aria-busy="true">
        <SkeletonText lines={4} />
      </div>
    );
  }

  if (review.state === 'error') {
    return (
      <div className="mk-rr">
        <ErrorState
          title={t('board.review.loadError')}
          {...(review.error ? { diagnostic: review.error } : {})}
        />
      </div>
    );
  }

  return (
    <div className="mk-rr" data-run-id={runId}>
      <div className="mk-rr__create">
        <Input
          value={newLabel}
          onChange={(e) => setNewLabel(e.target.value)}
          placeholder={t('board.review.labelPlaceholder')}
          aria-label={t('board.review.labelAria')}
        />
        <Button
          size="sm"
          loading={review.busy}
          loadingLabel={t('board.review.creating')}
          onClick={handleCreate}
          disabled={newLabel.trim() === ''}
        >
          {t('board.review.create')}
        </Button>
      </div>

      {review.checkpoints.length === 0 ? (
        <p className="mk-rr__empty-note">{t('board.review.emptyCheckpoints')}</p>
      ) : (
        <ul className="mk-rr__list" role="list" aria-label={t('board.review.listAria')}>
          {review.checkpoints.map((item) => (
            <li key={item.id} className="mk-rr__list-item">
              <button
                type="button"
                className={
                  'mk-rr__list-btn' +
                  (item.id === review.selectedCheckpointId ? ' mk-rr__list-btn--active' : '')
                }
                aria-pressed={item.id === review.selectedCheckpointId}
                onClick={() => review.selectCheckpoint(item.id)}
              >
                <span className="mk-rr__list-label">{item.label}</span>
                <span className="mk-rr__list-time">
                  {formatBoardTime(item.createdAt, locale) || '—'}
                </span>
              </button>
              <Button size="sm" variant="danger" onClick={() => setRollbackTarget(item)}>
                {t('board.review.rollback')}
              </Button>
            </li>
          ))}
        </ul>
      )}

      {selected ? (
        <section className="mk-rr__diff" aria-label={t('board.review.diffAria')}>
          <header className="mk-rr__diff-header">
            <span className="mk-rr__diff-title">{selected.label}</span>
            <Badge tone="info" dot>
              +{totals.additions} / −{totals.deletions}
            </Badge>
          </header>

          {review.diffLoading ? (
            <SkeletonText lines={6} />
          ) : review.diffError ? (
            <ErrorState
              title={t('board.review.diffLoadError')}
              {...(review.diffError ? { diagnostic: review.diffError } : {})}
            />
          ) : diffFiles.length === 0 ? (
            <EmptyState
              title={t('board.review.noDiff.title')}
              description={t('board.review.noDiff.desc')}
            />
          ) : (
            <div className="mk-rr__files">
              {diffFiles.map((file) => (
                <article key={file.path} className="mk-rr__file">
                  <header className="mk-rr__file-header">
                    <span className="mk-rr__file-path" title={file.path}>
                      {file.path}
                    </span>
                    <span className="mk-rr__file-stats">
                      <Badge tone="success">+{file.additions}</Badge>{' '}
                      <Badge tone="danger">−{file.deletions}</Badge>
                    </span>
                  </header>
                  <pre
                    className="mk-rr__diff-pre"
                    role="log"
                    aria-label={t('board.review.fileDiffAria', { path: file.path })}
                  >
                    {file.lines.map((line, idx) => (
                      <div
                        key={`${idx}-${line.kind}`}
                        className={`mk-rr__diff-line mk-rr__diff-line--${line.kind}`}
                      >
                        {line.text}
                      </div>
                    ))}
                  </pre>
                </article>
              ))}
            </div>
          )}
        </section>
      ) : null}

      {review.actionError ? (
        <p className="mk-rr__action-error" role="alert">
          {review.actionError}
          <button type="button" className="mk-rr__dismiss" onClick={review.clearActionError}>
            {t('common.close')}
          </button>
        </p>
      ) : null}

      {review.lastRollback ? (
        <p className="mk-rr__rollback-result mk-rr__rollback-result--ok" role="status">
          {t('board.review.rollbackResult', {
            run: review.lastRollback.runId,
            count: review.lastRollback.trackedFiles,
          })}
          {review.lastRollback.byteIdentical
            ? t('board.review.byteMatch')
            : t('board.review.byteMismatch')}
        </p>
      ) : null}

      <Modal
        open={rollbackTarget !== null}
        onClose={() => setRollbackTarget(null)}
        title={t('board.review.rollbackModal.title')}
        footer={
          <>
            <Button variant="secondary" onClick={() => setRollbackTarget(null)}>
              {t('common.cancel')}
            </Button>
            <Button
              variant="danger"
              loading={review.busy}
              loadingLabel={t('board.review.rollbackModal.rollingBack')}
              onClick={confirmRollback}
            >
              {t('board.review.rollbackModal.confirm')}
            </Button>
          </>
        }
      >
        <p>
          {t('board.review.rollbackModal.text', {
            run: runId,
            label: rollbackTarget?.label ?? '',
          })}
        </p>
      </Modal>
    </div>
  );
}
