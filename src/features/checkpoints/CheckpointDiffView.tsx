// SPDX-License-Identifier: MIT

/**
 * 检查点 diff 同屏视图（M1S12，F4 前端）。
 *
 * 主工作区 diff 标签的真实内容（M1S10 占位由本组件替换）：
 * - 左列检查点/快照历史，右列同屏 unified diff；
 * - worktree 检查点（M1S17）支持新建、查看 diff、逐项/整批「接受」（纯前端审查态）、一键回滚；
 * - 通用目录快照（M1S18）无 diff 命令，仅列出并支持回滚（回滚结果自带字节对拍）；
 * - 回滚走 Modal 二次确认，结果区可视化 byteIdentical 对拍结论。
 *
 * 安全（E4S4 纪律）：diff 经 parseUnifiedDiff 结构化后以 React 文本节点渲染（默认转义），
 * 全程不拼 HTML、不引 rehype-raw，diff 内容里的脚本/标签无法执行。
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
import type { CheckpointSummary, DirectorySnapshotSummary } from '../../lib/ipc';
import { useCheckpoints } from './useCheckpoints';
import { parseUnifiedDiff, summarizeDiff, type DiffFile } from './diffParser';
import './checkpoints.css';

function formatTs(ts: number | null): string {
  if (ts === null) return '—';
  const date = new Date(ts);
  if (Number.isNaN(date.getTime())) return '—';
  return date.toLocaleString('zh-CN', { hour12: false });
}

export interface CheckpointDiffViewProps {
  sessionId: string;
}

type RollbackTarget =
  | { kind: 'checkpoint'; id: string; label: string }
  | { kind: 'snapshot'; id: string; label: string };

export function CheckpointDiffView({ sessionId }: CheckpointDiffViewProps): React.JSX.Element {
  const { t } = useI18n();
  const cp = useCheckpoints(sessionId);

  const [newLabel, setNewLabel] = useState('');
  const [snapshotDir, setSnapshotDir] = useState('');
  const [snapshotLabel, setSnapshotLabel] = useState('');
  // 已「接受」的文件路径集合（纯前端审查态，key 绑定当前检查点，切换即重置）。
  const [accepted, setAccepted] = useState<ReadonlySet<string>>(new Set());
  const [rollbackTarget, setRollbackTarget] = useState<RollbackTarget | null>(null);

  const diffFiles = useMemo<DiffFile[]>(() => parseUnifiedDiff(cp.diffText), [cp.diffText]);
  const totals = useMemo(() => summarizeDiff(diffFiles), [diffFiles]);
  const allAccepted = diffFiles.length > 0 && accepted.size >= diffFiles.length;

  const selectedCheckpoint = cp.checkpoints.find((c) => c.id === cp.selectedCheckpointId);

  const toggleAccept = (path: string): void => {
    setAccepted((prev) => {
      const next = new Set(prev);
      if (next.has(path)) next.delete(path);
      else next.add(path);
      return next;
    });
  };

  const acceptAll = (): void => {
    setAccepted(new Set(diffFiles.map((file) => file.path)));
  };

  const handleSelectCheckpoint = (id: string): void => {
    setAccepted(new Set());
    cp.selectCheckpoint(id);
  };

  const handleCreateCheckpoint = (): void => {
    void cp.createCheckpoint(newLabel).then((ok) => {
      if (ok) setNewLabel('');
    });
  };

  const handleCreateSnapshot = (): void => {
    void cp.createSnapshot(snapshotDir, snapshotLabel).then((ok) => {
      if (ok) {
        setSnapshotDir('');
        setSnapshotLabel('');
      }
    });
  };

  const confirmRollback = (): void => {
    if (!rollbackTarget) return;
    const target = rollbackTarget;
    setRollbackTarget(null);
    if (target.kind === 'checkpoint') {
      void cp.rollbackCheckpoint(target.id);
    } else {
      void cp.rollbackSnapshot(target.id);
    }
  };

  if (cp.state === 'loading') {
    return (
      <div className="mk-cp" aria-busy="true">
        <SkeletonText lines={6} />
      </div>
    );
  }

  if (cp.state === 'error') {
    return (
      <div className="mk-cp">
        <ErrorState
          title={t('checkpoints.loadError')}
          {...(cp.error ? { diagnostic: cp.error } : {})}
          action={<Button onClick={() => window.location.reload()}>{t('common.retry')}</Button>}
        />
      </div>
    );
  }

  const hasAny = cp.checkpoints.length > 0 || cp.snapshots.length > 0;

  return (
    <div className="mk-cp">
      <div className="mk-cp__layout">
        {/* 左列：检查点与快照历史 + 新建入口 */}
        <aside className="mk-cp__sidebar" aria-label={t('checkpoints.sidebarAria')}>
          <section className="mk-cp__section">
            <h3 className="mk-cp__section-title">{t('checkpoints.newCheckpointTitle')}</h3>
            <div className="mk-cp__create">
              <Input
                value={newLabel}
                onChange={(e) => setNewLabel(e.target.value)}
                placeholder={t('checkpoints.labelPlaceholder')}
                aria-label={t('checkpoints.labelAria')}
              />
              <Button
                size="sm"
                loading={cp.busy}
                loadingLabel={t('checkpoints.creating')}
                onClick={handleCreateCheckpoint}
                disabled={newLabel.trim() === ''}
              >
                {t('checkpoints.create')}
              </Button>
            </div>
          </section>

          <section className="mk-cp__section">
            <h3 className="mk-cp__section-title">{t('checkpoints.checkpointSection')}</h3>
            {cp.checkpoints.length === 0 ? (
              <p className="mk-cp__empty-note">{t('checkpoints.emptyCheckpoints')}</p>
            ) : (
              <ul className="mk-cp__list" role="list">
                {cp.checkpoints.map((item: CheckpointSummary) => (
                  <li key={item.id} className="mk-cp__list-item">
                    <button
                      type="button"
                      className={
                        'mk-cp__list-btn' +
                        (item.id === cp.selectedCheckpointId ? ' mk-cp__list-btn--active' : '')
                      }
                      aria-pressed={item.id === cp.selectedCheckpointId}
                      onClick={() => handleSelectCheckpoint(item.id)}
                    >
                      <span className="mk-cp__list-label">{item.label}</span>
                      <span className="mk-cp__list-time">{formatTs(item.createdAt)}</span>
                    </button>
                    <Button
                      size="sm"
                      variant="danger"
                      onClick={() =>
                        setRollbackTarget({
                          kind: 'checkpoint',
                          id: item.id,
                          label: item.label,
                        })
                      }
                    >
                      {t('checkpoints.rollback')}
                    </Button>
                  </li>
                ))}
              </ul>
            )}
          </section>

          <section className="mk-cp__section">
            <h3 className="mk-cp__section-title">{t('checkpoints.snapshotSection')}</h3>
            <div className="mk-cp__create">
              <Input
                value={snapshotDir}
                onChange={(e) => setSnapshotDir(e.target.value)}
                placeholder={t('checkpoints.sourceDirPlaceholder')}
                aria-label={t('checkpoints.sourceDirAria')}
              />
              <Input
                value={snapshotLabel}
                onChange={(e) => setSnapshotLabel(e.target.value)}
                placeholder={t('checkpoints.snapshotLabelPlaceholder')}
                aria-label={t('checkpoints.snapshotLabelAria')}
              />
              <Button
                size="sm"
                loading={cp.busy}
                loadingLabel={t('checkpoints.creating')}
                onClick={handleCreateSnapshot}
                disabled={snapshotDir.trim() === '' || snapshotLabel.trim() === ''}
              >
                {t('checkpoints.createSnapshot')}
              </Button>
            </div>
            {cp.snapshots.length === 0 ? (
              <p className="mk-cp__empty-note">{t('checkpoints.emptySnapshots')}</p>
            ) : (
              <ul className="mk-cp__list" role="list">
                {cp.snapshots.map((item: DirectorySnapshotSummary) => (
                  <li key={item.id} className="mk-cp__list-item">
                    <div className="mk-cp__snap-meta">
                      <span className="mk-cp__list-label">{item.label}</span>
                      <span className="mk-cp__list-time" title={item.sourceDir}>
                        {formatTs(item.createdAt)} ·{' '}
                        {t('checkpoints.fileCount', { count: item.fileCount })}
                      </span>
                    </div>
                    <Button
                      size="sm"
                      variant="danger"
                      onClick={() =>
                        setRollbackTarget({
                          kind: 'snapshot',
                          id: item.id,
                          label: item.label,
                        })
                      }
                    >
                      {t('checkpoints.rollback')}
                    </Button>
                  </li>
                ))}
              </ul>
            )}
          </section>
        </aside>

        {/* 右列：同屏 diff 与审查操作 */}
        <section className="mk-cp__diff" aria-label={t('checkpoints.diffAria')}>
          {!hasAny ? (
            <EmptyState
              title={t('checkpoints.empty.title')}
              description={t('checkpoints.empty.desc')}
            />
          ) : !selectedCheckpoint ? (
            <EmptyState
              title={t('checkpoints.select.title')}
              description={t('checkpoints.select.desc')}
            />
          ) : (
            <>
              <header className="mk-cp__diff-header">
                <div className="mk-cp__diff-title">
                  <h3>{selectedCheckpoint.label}</h3>
                  <Badge tone="info" dot>
                    +{totals.additions} / −{totals.deletions}
                  </Badge>
                </div>
                <div className="mk-cp__diff-actions">
                  <span className="mk-cp__accepted-count" role="status">
                    {t('checkpoints.acceptedCount', {
                      accepted: accepted.size,
                      total: diffFiles.length,
                    })}
                  </span>
                  <Button size="sm" variant="secondary" onClick={acceptAll} disabled={allAccepted}>
                    {t('checkpoints.acceptAll')}
                  </Button>
                </div>
              </header>

              {cp.diffLoading ? (
                <SkeletonText lines={8} />
              ) : cp.diffError ? (
                <ErrorState
                  title={t('checkpoints.diffLoadError')}
                  {...(cp.diffError ? { diagnostic: cp.diffError } : {})}
                />
              ) : diffFiles.length === 0 ? (
                <EmptyState
                  title={t('checkpoints.noDiff.title')}
                  description={t('checkpoints.noDiff.desc')}
                />
              ) : (
                <div className="mk-cp__files">
                  {diffFiles.map((file) => {
                    const isAccepted = accepted.has(file.path);
                    return (
                      <article key={file.path} className="mk-cp__file">
                        <header className="mk-cp__file-header">
                          <span className="mk-cp__file-path" title={file.path}>
                            {file.path}
                          </span>
                          <span className="mk-cp__file-stats">
                            <Badge tone="success">+{file.additions}</Badge>{' '}
                            <Badge tone="danger">−{file.deletions}</Badge>{' '}
                            <Button
                              size="sm"
                              variant={isAccepted ? 'success' : 'tertiary'}
                              aria-pressed={isAccepted}
                              onClick={() => toggleAccept(file.path)}
                            >
                              {isAccepted ? t('checkpoints.accepted') : t('checkpoints.acceptFile')}
                            </Button>
                          </span>
                        </header>
                        <pre
                          className="mk-cp__diff-pre"
                          role="log"
                          aria-label={t('checkpoints.fileDiffAria', { path: file.path })}
                        >
                          {file.lines.map((line, idx) => (
                            <div
                              key={`${idx}-${line.kind}`}
                              className={`mk-cp__diff-line mk-cp__diff-line--${line.kind}`}
                            >
                              {line.text}
                            </div>
                          ))}
                        </pre>
                      </article>
                    );
                  })}
                </div>
              )}
            </>
          )}

          {cp.actionError ? (
            <p className="mk-cp__action-error" role="alert">
              {cp.actionError}
              <button type="button" className="mk-cp__dismiss" onClick={cp.clearActionError}>
                {t('common.close')}
              </button>
            </p>
          ) : null}

          {cp.lastRollback ? (
            <p
              className={
                'mk-cp__rollback-result' +
                (cp.lastRollback.result.byteIdentical
                  ? ' mk-cp__rollback-result--ok'
                  : ' mk-cp__rollback-result--warn')
              }
              role="status"
            >
              {cp.lastRollback.kind === 'checkpoint'
                ? t('checkpoints.rollbackCheckpoint', {
                    count: cp.lastRollback.result.trackedFiles,
                  })
                : t('checkpoints.rollbackSnapshot', {
                    count: cp.lastRollback.result.filesRestored,
                  })}
              {t('checkpoints.byteCheck')}
              {cp.lastRollback.result.byteIdentical
                ? t('checkpoints.byteMatch')
                : t('checkpoints.byteMismatch')}
            </p>
          ) : null}
        </section>
      </div>

      <Modal
        open={rollbackTarget !== null}
        onClose={() => setRollbackTarget(null)}
        title={t('checkpoints.rollbackModal.title')}
        footer={
          <>
            <Button variant="secondary" onClick={() => setRollbackTarget(null)}>
              {t('common.cancel')}
            </Button>
            <Button
              variant="danger"
              loading={cp.busy}
              loadingLabel={t('checkpoints.rollbackModal.rollingBack')}
              onClick={confirmRollback}
            >
              {t('checkpoints.rollbackModal.confirm')}
            </Button>
          </>
        }
      >
        <p>{t('checkpoints.rollbackModal.text', { label: rollbackTarget?.label ?? '' })}</p>
      </Modal>
    </div>
  );
}
