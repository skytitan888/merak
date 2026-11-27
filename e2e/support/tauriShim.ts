// SPDX-License-Identifier: MIT

/**
 * Tauri 运行时 E2E 替身（M1S2）。
 *
 * 设计与 src/test/mockTauri.ts 同构（核对 @tauri-apps/api@2.x 真实调用链）：
 * - 命令：invoke(cmd,args) → window.__TAURI_INTERNALS__.invoke；
 * - 事件：listen 先 transformCallback 拿数字 id，再 invoke('plugin:event|listen')
 *   取回 eventId；后端事件以 {id,event,payload} 信封回传到该 callback。
 *
 * 与 vitest 替身的差别：本文件必须**完全自包含**——Playwright 的 addInitScript
 * 会把函数序列化后在页面上下文执行，不能闭包引用 Node 侧变量。所有状态（会话/
 * 消息/配置）与命令处理器都内建在函数体内，并挂一个只读调试句柄 window.__merakE2E
 * 供 spec 断言与种子注入。
 *
 * send_message 不只是回 null：它落库用户消息、生成一条确定性 assistant 回复，
 * 再经真实事件通道投递 streamChunkEvent/streamDoneEvent，使 useChat 的流式累积
 * 与收尾逻辑在无原生壳下完整跑通。
 */

type InvokeArgs = Record<string, unknown>;
type InternalsCallback = (message: unknown) => void;
type CommandHandler = (args: InvokeArgs) => unknown;

interface SeedSession {
  id: string;
  title: string;
}

/** addInitScript 入口：无参、无外部引用，整个替身随页面文档在任何脚本前安装。 */
export function tauriShimInit(): void {
  // 防止 HMR/重复初始化叠加状态。
  if (window.__TAURI_INTERNALS__) {
    return;
  }

  let sessionSeq = 0;
  let messageSeq = 0;
  let callbackSeq = 1;
  let eventSeq = 1;

  const callbacks = new Map<number, InternalsCallback>();
  const eventListeners = new Map<string, Map<number, number>>();
  const calls: { cmd: string; args: InvokeArgs | undefined }[] = [];
  const unknownCommands: string[] = [];

  const now = (): number => Date.now();
  const nextSessionId = (): string => `e2e-session-${(sessionSeq += 1)}`;
  const nextMessageId = (): string => `e2e-msg-${(messageSeq += 1)}`;

  const makeSession = (id: string, title: string) => ({
    id,
    title,
    createdAt: now(),
    updatedAt: now(),
    messageCount: 0,
    archived: false,
  });

  // 预置一个会话，让首屏 list_sessions 直接 ready，避免依赖自动创建的时序。
  const seeded: SeedSession[] = [{ id: 'e2e-session-seed', title: 'E2E seeded session' }];
  const sessions = new Map<string, ReturnType<typeof makeSession>>();
  const messages = new Map<string, Array<Record<string, unknown>>>();
  for (const seed of seeded) {
    sessions.set(seed.id, makeSession(seed.id, seed.title));
    messages.set(seed.id, []);
  }

  const defaultConfig = {
    schemaVersion: 5,
    telemetryEnabled: false,
    approvalMode: 'balanced',
    activeProviderId: null,
    theme: 'system',
    trustedTools: [],
    dataEgressEnabled: false,
    modelTrainingEnabled: false,
    hotkey: 'Ctrl+Shift+M',
    language: 'en',
  };
  const config = { ...defaultConfig };

  /** 向某事件频道的所有监听 callback 回传信封（复刻 mapEvent 的解包路径）。 */
  function emit(eventName: string, payload: unknown): void {
    const set = eventListeners.get(eventName);
    if (!set) return;
    for (const [eventId, callbackId] of Array.from(set.entries())) {
      const cb = callbacks.get(callbackId);
      cb?.({ id: eventId, event: eventName, payload });
    }
  }

  function pushMessage(sessionId: string, role: string, content: string): Record<string, unknown> {
    const list = messages.get(sessionId) ?? [];
    const msg = {
      id: nextMessageId(),
      sessionId,
      role,
      content,
      createdAt: now(),
    };
    list.push(msg);
    messages.set(sessionId, list);
    const summary = sessions.get(sessionId);
    if (summary) {
      summary.messageCount = list.length;
      summary.updatedAt = now();
    }
    return msg;
  }

  const handlers: Record<string, CommandHandler> = {
    'plugin:event|listen': (args) => {
      const eventName = String(args.event);
      const handlerId = Number(args.handler);
      const eventId = eventSeq;
      eventSeq += 1;
      const set = eventListeners.get(eventName) ?? new Map<number, number>();
      set.set(eventId, handlerId);
      eventListeners.set(eventName, set);
      return Promise.resolve(eventId);
    },
    'plugin:event|unlisten': (args) => {
      const eventName = String(args.event);
      const eventId = Number(args.eventId);
      eventListeners.get(eventName)?.delete(eventId);
      return Promise.resolve(null);
    },
    'plugin:event|emit': () => Promise.resolve(null),
    'plugin:event|emit_to': () => Promise.resolve(null),

    list_sessions: (args) => {
      const query = typeof args.query === 'string' ? args.query.trim() : '';
      const scope = typeof args.scope === 'string' ? args.scope : 'active';
      let rows = Array.from(sessions.values());
      if (scope === 'active') rows = rows.filter((s) => !s.archived);
      if (scope === 'archived') rows = rows.filter((s) => s.archived);
      if (query) rows = rows.filter((s) => s.title.includes(query));
      rows.sort((a, b) => b.updatedAt - a.updatedAt);
      return Promise.resolve(rows);
    },
    create_session: (args) => {
      const id = nextSessionId();
      const title =
        typeof args.title === 'string' && args.title.trim() ? args.title : 'New session';
      const summary = makeSession(id, title);
      sessions.set(id, summary);
      messages.set(id, []);
      return Promise.resolve(summary);
    },
    rename_session: (args) => {
      const summary = sessions.get(String(args.sessionId));
      if (summary) summary.title = String(args.title);
      return Promise.resolve(null);
    },
    delete_session: (args) => {
      const id = String(args.sessionId);
      sessions.delete(id);
      messages.delete(id);
      return Promise.resolve(null);
    },
    archive_session: (args) => {
      const summary = sessions.get(String(args.sessionId));
      if (summary) summary.archived = true;
      return Promise.resolve(null);
    },
    restore_session: (args) => {
      const summary = sessions.get(String(args.sessionId));
      if (summary) summary.archived = false;
      return Promise.resolve(null);
    },
    get_session_messages: (args) => Promise.resolve(messages.get(String(args.sessionId)) ?? []),
    get_session_messages_page: (args) => {
      const sessionId = String(args.sessionId);
      const page = (args.page ?? { limit: 20, offset: 0 }) as {
        limit: number;
        offset: number;
      };
      const all = messages.get(sessionId) ?? [];
      // 后端按倒序取窗再翻正序；这里直接对正序数组做尾部窗口，等价于最新一页。
      const window = all.slice(
        Math.max(0, all.length - page.limit - page.offset),
        all.length - page.offset
      );
      return Promise.resolve({
        messages: window,
        total: all.length,
        limit: page.limit,
        offset: page.offset,
        hasMore: page.offset + window.length < all.length,
      });
    },
    send_message: (args) => {
      const sessionId = String(args.sessionId);
      const content = String(args.content ?? '');
      pushMessage(sessionId, 'user', content);
      const reply = `E2E reply: ${content}`;
      // 与真实后端一致：assistant 完整回复在流收尾落库（这里同步入存储，事件仍异步投递）。
      pushMessage(sessionId, 'assistant', reply);
      // 异步投递流事件，复刻真实后端「命令立即返回、事件随后回流」。
      // 频道名必须对齐 bindings.ts 的 makeEvent(kebab-case)，而非 TS 访问器的 camelCase。
      setTimeout(() => {
        emit('stream-chunk-event', { sessionId, delta: reply });
        emit('stream-done-event', { sessionId });
      }, 30);
      return Promise.resolve(null);
    },
    cancel_stream: () => Promise.resolve(null),

    get_config: () => Promise.resolve({ ...config }),
    update_config: (args) => {
      Object.assign(config, args.config ?? {});
      return Promise.resolve({ ...config });
    },
    update_privacy_toggles: (args) => {
      const input = (args.input ?? {}) as {
        dataEgressEnabled?: boolean;
        modelTrainingEnabled?: boolean;
      };
      if (typeof input.dataEgressEnabled === 'boolean')
        config.dataEgressEnabled = input.dataEgressEnabled;
      if (typeof input.modelTrainingEnabled === 'boolean')
        config.modelTrainingEnabled = input.modelTrainingEnabled;
      return Promise.resolve({ ...config });
    },
    set_hotkey: (args) => {
      const input = (args.input ?? {}) as { hotkey?: string };
      if (input.hotkey) config.hotkey = input.hotkey;
      return Promise.resolve({ ...config });
    },
    register_hotkey: () => Promise.resolve(config.hotkey),

    list_providers: () => Promise.resolve([]),
    list_mcp_servers: () => Promise.resolve([]),
    mcp_status_snapshot: () => Promise.resolve([]),
    list_pending_approvals: () => Promise.resolve([]),
    list_local_grants: () => Promise.resolve([]),
    list_timeline_nodes: () => Promise.resolve([]),
    list_checkpoints: () => Promise.resolve([]),
    list_directory_snapshots: () => Promise.resolve([]),
    query_audit_events: () => Promise.resolve([]),
    query_task_audit_chain: () => Promise.resolve([]),
  };

  const internals = {
    invoke: (cmd: string, args?: InvokeArgs): Promise<unknown> => {
      calls.push({ cmd, args });
      const builtin = handlers[cmd];
      if (builtin) return Promise.resolve(builtin(args ?? {}));
      // E2E 偏韧性：未显式建模的命令回空集合而非 reject，保证任意路由可启动；
      // 同时记录到调试句柄，spec 可据此发现遗漏的契约。
      if (!unknownCommands.includes(cmd)) unknownCommands.push(cmd);
      return Promise.resolve(null);
    },
    transformCallback: (cb: InternalsCallback): number => {
      const id = callbackSeq;
      callbackSeq += 1;
      callbacks.set(id, cb);
      return id;
    },
    unregisterCallback: (id: number): void => {
      callbacks.delete(id);
    },
    metadata: {
      currentWindow: { label: 'main' },
      currentWebview: { label: 'main' },
    },
  };

  const eventPluginInternals = {
    unregisterListener: (event: string, eventId: number): void => {
      eventListeners.get(event)?.delete(eventId);
    },
  };

  Object.defineProperty(window, '__TAURI_INTERNALS__', {
    value: internals,
    writable: true,
    configurable: true,
  });
  Object.defineProperty(window, '__TAURI_EVENT_PLUGIN_INTERNALS__', {
    value: eventPluginInternals,
    writable: true,
    configurable: true,
  });

  // 只读调试/种子句柄（应用代码不依赖它，仅 E2E spec 使用）。
  Object.defineProperty(window, '__merakE2E', {
    value: {
      calls,
      unknownCommands,
      sessions: () => Array.from(sessions.values()),
      messages: (sessionId: string) => messages.get(sessionId) ?? [],
      emit,
      seedSession: (title: string): string => {
        const id = nextSessionId();
        sessions.set(id, makeSession(id, title));
        messages.set(id, []);
        return id;
      },
    },
    writable: false,
    configurable: true,
  });
}
