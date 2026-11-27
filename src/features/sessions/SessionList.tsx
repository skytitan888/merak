// SPDX-License-Identifier: MIT

/**
 * 会话侧栏（E4S5）：搜索 + 新建 + 会话列表（重命名/删除）。
 *
 * 纯展示+交互组件，数据全部来自 useSessions；当前选中会话由父组件受控传入。
 * 破坏性删除走 Modal 二次确认（对齐 MCP 设置的删除范式），重命名就地行内编辑。
 */
import { useEffect, useRef, useState } from 'react';

import {
  Badge,
  Button,
  EmptyState,
  ErrorState,
  Input,
  Modal,
  Skeleton,
  VirtualList,
} from '../../components/ui';
import { useI18n } from '../../lib/i18n';
import type { MessageKey } from '../../lib/i18n';
import type { SessionArchiveScopeDto, SessionSummary } from '../../lib/ipc';
import type { SessionLoadState } from './useSessions';

/**
 * 会话数达到该阈值且不在行内编辑时启用虚拟滚动（M1S13）。
 * 常规会话量保持全量渲染，避免虚拟化在小列表上引入额外复杂度；
 * 行内编辑时强制走原始路径，防止虚拟窗口卸载正在编辑的输入框。
 */
const VIRTUALIZE_THRESHOLD = 50;

/** 虚拟列表的定高行（px），与 .mk-sessions__item 的实际高度对齐。 */
const SESSION_ROW_HEIGHT = 72;

export interface SessionListProps {
  sessions: SessionSummary[];
  state: SessionLoadState;
  error: string | null;
  query: string;
  activeId: string | null;
  busyId: string | null;
  busyCreate: boolean;
  onQueryChange: (query: string) => void;
  onRefresh: () => void;
  onCreate: () => void;
  onSelect: (sessionId: string) => void;
  onRename: (sessionId: string, title: string) => void;
  onDelete: (sessionId: string) => void;
  /** 归档（软删除，不删数据）。 */
  onArchive: (sessionId: string) => void;
  /** 从归档恢复。 */
  onRestore: (sessionId: string) => void;
  /** 当前列表的归档范围。 */
  archiveScope: SessionArchiveScopeDto;
  /** 切换活跃/归档/全部范围。 */
  onScopeChange: (scope: SessionArchiveScopeDto) => void;
}

const SCOPE_OPTIONS: readonly { value: SessionArchiveScopeDto; labelKey: MessageKey }[] = [
  { value: 'active', labelKey: 'sessions.scope.active' },
  { value: 'archived', labelKey: 'sessions.scope.archived' },
  { value: 'all', labelKey: 'sessions.scope.all' },
];

export function SessionList({
  sessions,
  state,
  error,
  query,
  activeId,
  busyId,
  busyCreate,
  onQueryChange,
  onRefresh,
  onCreate,
  onSelect,
  onRename,
  onDelete,
  onArchive,
  onRestore,
  archiveScope,
  onScopeChange,
}: SessionListProps): React.JSX.Element {
  const { t } = useI18n();
  const [editingId, setEditingId] = useState<string | null>(null);
  const [draftTitle, setDraftTitle] = useState('');
  const [deleteTarget, setDeleteTarget] = useState<SessionSummary | null>(null);
  const editInputRef = useRef<HTMLInputElement>(null);

  // 进入编辑态时聚焦并选中现有标题。
  useEffect(() => {
    if (editingId !== null) {
      editInputRef.current?.focus();
      editInputRef.current?.select();
    }
  }, [editingId]);

  const startRename = (session: SessionSummary): void => {
    setEditingId(session.id);
    setDraftTitle(session.title);
  };

  const commitRename = (): void => {
    if (editingId === null) return;
    const title = draftTitle.trim();
    // 空标题不提交（后端会回退默认标题，但前端直接取消更省一次往返）。
    if (title !== '') {
      onRename(editingId, title);
    }
    setEditingId(null);
  };

  const cancelRename = (): void => {
    setEditingId(null);
  };

  const confirmDelete = (): void => {
    if (deleteTarget) {
      onDelete(deleteTarget.id);
      setDeleteTarget(null);
    }
  };

  // 单条会话渲染，原始路径与虚拟列表共用同一份 JSX，避免两套实现漂移。
  const renderSessionItem = (session: SessionSummary): React.JSX.Element => {
    const isActive = session.id === activeId;
    const isEditing = session.id === editingId;
    const isBusy = session.id === busyId;
    return (
      <article
        key={session.id}
        role="listitem"
        className={['mk-sessions__item', isActive ? 'mk-sessions__item--active' : ''].join(' ')}
      >
        {isEditing ? (
          <div className="mk-sessions__rename">
            <Input
              ref={editInputRef}
              value={draftTitle}
              onChange={(e) => setDraftTitle(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Enter') commitRename();
                if (e.key === 'Escape') cancelRename();
              }}
              aria-label={t('sessions.titleInput')}
            />
            <div className="mk-sessions__rename-actions">
              <Button size="sm" variant="primary" onClick={commitRename}>
                {t('sessions.save')}
              </Button>
              <Button size="sm" variant="tertiary" onClick={cancelRename}>
                {t('common.cancel')}
              </Button>
            </div>
          </div>
        ) : (
          <>
            <button
              type="button"
              className="mk-sessions__select"
              onClick={() => onSelect(session.id)}
              aria-current={isActive ? 'page' : undefined}
            >
              <span className="mk-sessions__title" title={session.title}>
                {session.title}
                {session.archived ? (
                  <Badge tone="neutral" className="mk-sessions__archived-badge">
                    {t('sessions.archivedBadge')}
                  </Badge>
                ) : null}
              </span>
              <span className="mk-sessions__meta">
                <Badge tone="neutral">{t('messages.count', { count: session.messageCount })}</Badge>
              </span>
            </button>
            <div className="mk-sessions__item-actions">
              <button
                type="button"
                className="mk-sessions__icon-btn"
                onClick={() => startRename(session)}
                aria-label={t('sessions.renameAria', { title: session.title })}
                disabled={isBusy}
              >
                {t('sessions.rename')}
              </button>
              {session.archived ? (
                <button
                  type="button"
                  className="mk-sessions__icon-btn"
                  onClick={() => onRestore(session.id)}
                  aria-label={t('sessions.restoreAria', { title: session.title })}
                  disabled={isBusy}
                >
                  {t('sessions.restore')}
                </button>
              ) : (
                <button
                  type="button"
                  className="mk-sessions__icon-btn"
                  onClick={() => onArchive(session.id)}
                  aria-label={t('sessions.archiveAria', { title: session.title })}
                  disabled={isBusy}
                >
                  {t('sessions.archive')}
                </button>
              )}
              <button
                type="button"
                className="mk-sessions__icon-btn mk-sessions__icon-btn--danger"
                onClick={() => setDeleteTarget(session)}
                aria-label={t('sessions.deleteAria', { title: session.title })}
                disabled={isBusy}
              >
                {t('sessions.delete')}
              </button>
            </div>
          </>
        )}
      </article>
    );
  };

  const canVirtualize = sessions.length >= VIRTUALIZE_THRESHOLD && editingId === null;

  return (
    <aside className="mk-sessions" aria-label={t('sessions.sidebarAria')}>
      <div className="mk-sessions__toolbar">
        <Button
          variant="primary"
          size="sm"
          onClick={onCreate}
          loading={busyCreate}
          loadingLabel={t('sessions.creating')}
          className="mk-sessions__create"
        >
          {t('sessions.newButton')}
        </Button>
        <Input
          value={query}
          onChange={(e) => onQueryChange(e.target.value)}
          placeholder={t('sessions.searchPlaceholder')}
          aria-label={t('sessions.searchAria')}
          leadingIcon={<span aria-hidden="true">🔍</span>}
        />
      </div>

      <div className="mk-sessions__scope" role="group" aria-label={t('sessions.scopeGroupLabel')}>
        {SCOPE_OPTIONS.map((option) => (
          <button
            key={option.value}
            type="button"
            className={[
              'mk-sessions__scope-btn',
              archiveScope === option.value ? 'mk-sessions__scope-btn--active' : '',
            ].join(' ')}
            aria-pressed={archiveScope === option.value}
            onClick={() => onScopeChange(option.value)}
          >
            {t(option.labelKey)}
          </button>
        ))}
      </div>

      <div className="mk-sessions__list" role="list">
        {state === 'loading' ? (
          <div
            className="mk-sessions__skeletons"
            aria-busy="true"
            aria-label={t('sessions.loadingList')}
          >
            <Skeleton width="100%" height={56} />
            <Skeleton width="100%" height={56} />
            <Skeleton width="90%" height={56} />
          </div>
        ) : state === 'error' ? (
          <ErrorState
            message={t('sessions.loadError')}
            {...(error ? { diagnostic: error } : {})}
            onRetry={onRefresh}
            retryLabel={t('common.retry')}
          />
        ) : sessions.length === 0 ? (
          <EmptyState
            title={
              query.trim() !== ''
                ? t('sessions.empty.search')
                : archiveScope === 'archived'
                  ? t('sessions.empty.archived')
                  : t('sessions.empty.active')
            }
            description={
              query.trim() !== ''
                ? t('sessions.empty.searchDesc')
                : archiveScope === 'archived'
                  ? t('sessions.empty.archivedDesc')
                  : t('sessions.empty.activeDesc')
            }
            action={
              query.trim() === '' && archiveScope !== 'archived' ? (
                <Button size="sm" onClick={onCreate}>
                  {t('sessions.createFirst')}
                </Button>
              ) : undefined
            }
          />
        ) : canVirtualize ? (
          <VirtualList
            items={sessions}
            itemHeight={SESSION_ROW_HEIGHT}
            getItemKey={(session) => session.id}
            renderItem={(session) => renderSessionItem(session)}
            ariaLabel={t('sessions.sidebarAria')}
            className="mk-sessions__virtual"
          />
        ) : (
          sessions.map((session) => renderSessionItem(session))
        )}
      </div>

      <Modal
        open={deleteTarget !== null}
        onClose={() => setDeleteTarget(null)}
        title={t('sessions.deleteModal.title')}
        footer={
          <>
            <Button variant="tertiary" onClick={() => setDeleteTarget(null)}>
              {t('common.cancel')}
            </Button>
            <Button
              variant="danger"
              onClick={confirmDelete}
              loading={busyId === deleteTarget?.id}
              loadingLabel={t('sessions.deleteModal.deleting')}
            >
              {t('sessions.deleteModal.confirm')}
            </Button>
          </>
        }
      >
        <p className="mk-sessions__delete-text">
          {t('sessions.deleteModal.text', {
            title: deleteTarget?.title ?? '',
            count: deleteTarget?.messageCount ?? 0,
          })}
        </p>
      </Modal>
    </aside>
  );
}
