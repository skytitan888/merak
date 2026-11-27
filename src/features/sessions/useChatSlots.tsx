// SPDX-License-Identifier: MIT

/**
 * 对话区编排 hook（E4S4 流式 + E4S5 会话管理 + E2S2 外壳 + E2S3 路由）。
 *
 * E2S3 起 AppShell 所有权上移到 App（导航栏全局常驻、路由统一），本 hook 只产出对话所需的两个
 * 片段：`sidebar`（外壳中栏，会话列表）与 `workspace`（主工作区），由 App 按当前路由装配。
 * 数据编排（useSessions/useChat）集中于此，一次调用产出共享同一状态的两个片段。
 *
 * 会话生命周期在本层受控：useSessions 管摘要列表/CRUD/搜索，useChat 管当前会话的消息与流。
 * - 首载列表 ready 后自动选中最近活动的会话；没有会话时自动建一个，保证总有可对话目标。
 * - 删除当前会话后自动切到剩余的最近会话，无剩余则新建。
 * - 流收尾触发摘要重拉（首条消息的自动标题、消息计数、排序都在后端落库后收敛）。
 */
import { useCallback, useEffect, useRef, useState } from 'react';

import { Toast, ToastViewport } from '../../components/ui';
import { useI18n } from '../../lib/i18n';
import { CheckpointDiffView } from '../checkpoints/CheckpointDiffView';
import { TimelinePanel } from '../timeline/TimelinePanel';
import { WorkspaceTabs } from '../workspace/WorkspaceTabs';
import { ChatComposer } from './ChatComposer';
import { MessageList } from './MessageList';
import { SessionList } from './SessionList';
import { useChat } from './useChat';
import { useSessions } from './useSessions';
import './ChatView.css';

interface SuccessToast {
  key: number;
  text: string;
}

export interface ChatSlots {
  /** 外壳中栏：会话列表。 */
  sidebar: React.JSX.Element;
  /** 主工作区：对话面板（含 toast 层）。 */
  workspace: React.JSX.Element;
}

/**
 * 对话区编排：保留全部数据编排，返回外壳需要的两个片段。
 * App 在 chat 路由下把 sidebar 交给 AppShell、workspace 放进主区。
 */
export function useChatSlots(): ChatSlots {
  const {
    sessions,
    state: sessionState,
    error: sessionError,
    query,
    busyId,
    busyCreate,
    actionError,
    clearActionError,
    refresh,
    create,
    rename,
    remove,
    archive,
    restore,
    archiveScope,
    setArchiveScope,
    setQuery,
  } = useSessions();
  const { t } = useI18n();

  const [activeId, setActiveId] = useState<string | null>(null);
  const [success, setSuccess] = useState<SuccessToast | null>(null);
  // 标记是否已做过首载自动选择，避免搜索过滤后 effect 反复改选中态。
  const didInitSelection = useRef(false);

  // 成功 toast 自动消失；key 变化即重新计时（连续动作不会吞掉新提示）。
  useEffect(() => {
    if (!success) return;
    const timer = window.setTimeout(() => setSuccess(null), 3500);
    return () => window.clearTimeout(timer);
  }, [success]);

  // 列表首次 ready：选中最近会话；一个都没有则自动创建。
  useEffect(() => {
    if (didInitSelection.current || sessionState !== 'ready') {
      return;
    }
    didInitSelection.current = true;
    if (sessions.length > 0) {
      // 经一次微任务再写选中态，避免 effect 体同步 setState 触发级联渲染（react-hooks 规则）。
      const firstId = sessions[0]?.id ?? null;
      void Promise.resolve().then(() => setActiveId(firstId));
    } else {
      void create().then((id) => {
        if (id) setActiveId(id);
      });
    }
    // 仅在首载 ready 边沿执行一次；create 引用稳定（依赖 refresh/load）。
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [sessionState]);

  const handleCreate = useCallback((): void => {
    void create().then((id) => {
      if (id) {
        setActiveId(id);
        setSuccess({ key: Date.now(), text: t('sessions.toast.created') });
      }
    });
  }, [create, t]);

  const handleRename = useCallback(
    (sessionId: string, title: string): void => {
      void rename(sessionId, title).then((ok) => {
        if (ok) setSuccess({ key: Date.now(), text: t('sessions.toast.renamed') });
      });
    },
    [rename, t]
  );

  const handleDelete = useCallback(
    (sessionId: string): void => {
      void remove(sessionId).then((ok) => {
        if (!ok) return;
        setSuccess({ key: Date.now(), text: t('sessions.toast.deleted') });
        if (sessionId !== activeId) return;
        // 删的是当前会话：切到剩余最近会话，没有则新建。
        const remaining = sessions.filter((s) => s.id !== sessionId);
        if (remaining.length > 0) {
          setActiveId(remaining[0]?.id ?? null);
        } else {
          setActiveId(null);
          void create().then((id) => {
            if (id) setActiveId(id);
          });
        }
      });
    },
    [activeId, create, remove, sessions, t]
  );

  // 归档（软删除）：成功后若归档的是当前会话，切到剩余最近会话（不自动新建，归档列表可恢复）。
  const handleArchive = useCallback(
    (sessionId: string): void => {
      void archive(sessionId).then((ok) => {
        if (!ok) return;
        setSuccess({ key: Date.now(), text: t('sessions.toast.archived') });
        if (sessionId !== activeId) return;
        const remaining = sessions.filter((s) => s.id !== sessionId);
        setActiveId(remaining[0]?.id ?? null);
      });
    },
    [activeId, archive, sessions, t]
  );

  const handleRestore = useCallback(
    (sessionId: string): void => {
      void restore(sessionId).then((ok) => {
        if (ok) setSuccess({ key: Date.now(), text: t('sessions.toast.restored') });
      });
    },
    [restore, t]
  );

  // 流收尾后重拉摘要（自动标题/计数/排序）。useChat 在 done/error/命令失败时统一回调。
  const handleMessagesSettled = useCallback(() => {
    void refresh();
  }, [refresh]);

  const chat = useChat(
    // activeId 在首载自动选择前可能为 null；给一个稳定占位 id，选择完成即切换并挂载历史。
    activeId
      ? { sessionId: activeId, onMessagesSettled: handleMessagesSettled }
      : { sessionId: '__pending__', onMessagesSettled: handleMessagesSettled }
  );

  const sidebar = (
    <SessionList
      sessions={sessions}
      state={sessionState}
      error={sessionError}
      query={query}
      activeId={activeId}
      busyId={busyId}
      busyCreate={busyCreate}
      onQueryChange={setQuery}
      onRefresh={() => void refresh()}
      onCreate={handleCreate}
      onSelect={setActiveId}
      onRename={handleRename}
      onDelete={handleDelete}
      onArchive={handleArchive}
      onRestore={handleRestore}
      archiveScope={archiveScope}
      onScopeChange={setArchiveScope}
    />
  );

  const workspace = (
    <>
      <div className="mk-chat">
        <header className="mk-chat__header">
          <div className="mk-chat__header-row">
            <h1 className="mk-chat__title">
              {sessions.find((s) => s.id === activeId)?.title ?? 'Merak'}
            </h1>
            <nav className="mk-chat__nav-group" aria-label={t('sessions.chat.navAria')}>
              <a className="mk-chat__nav" href="#/providers">
                {t('sessions.chat.navProviders')}
              </a>
              <a className="mk-chat__nav" href="#/mcp">
                {t('sessions.chat.navMcp')}
              </a>
            </nav>
          </div>
          <p className="mk-chat__subtitle">{t('sessions.chat.subtitle')}</p>
        </header>

        {/* M1S10 主工作区标签：timeline 收编为标签之一，非活跃标签不挂载（key 绑定会话，切换即重置）。
            M1S12 起 diff 标签挂检查点同屏视图，同样仅活跃时挂载，避免后台空拉 IPC。 */}
        {activeId ? (
          <WorkspaceTabs
            key={activeId}
            timeline={<TimelinePanel sessionId={activeId} />}
            diff={<CheckpointDiffView sessionId={activeId} />}
          />
        ) : null}

        {chat.error ? (
          <div className="mk-chat__error" role="alert">
            {chat.error}
          </div>
        ) : null}

        <div className="mk-chat__body">
          {chat.loadingHistory ? (
            <div className="mk-chat__history-busy" aria-busy="true">
              {t('sessions.historyLoading')}
            </div>
          ) : null}
          <MessageList
            messages={chat.messages}
            onRetry={() => void chat.retry()}
            hasMoreHistory={chat.hasMoreHistory}
            loadingOlder={chat.loadingOlder}
            onLoadOlder={() => void chat.loadOlder()}
            {...(activeId ? { resetKey: activeId } : {})}
          />
        </div>

        <footer className="mk-chat__footer">
          <ChatComposer
            status={chat.status}
            onSend={(content) => void chat.send(content)}
            onCancel={chat.cancel}
          />
        </footer>
      </div>

      <ToastViewport>
        {actionError ? (
          <Toast tone="danger" onClose={clearActionError}>
            {actionError}
          </Toast>
        ) : null}
        {success ? <Toast tone="success">{success.text}</Toast> : null}
      </ToastViewport>
    </>
  );

  return { sidebar, workspace };
}
