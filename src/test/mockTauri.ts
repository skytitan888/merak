// SPDX-License-Identifier: MIT

/**
 * Tauri 运行时测试替身（E1S5「Tauri 测试模式」）。
 *
 * 生产代码只经 src/lib/ipc 的 ipc/ipcEvents 访问原生桥。核对已安装的
 * @tauri-apps/api@2.12.5 源码后，Tauri 2 的真实调用链是：
 * - 命令：`invoke(cmd,args)` → `window.__TAURI_INTERNALS__.invoke(cmd,args,options)`；
 * - 事件：`listen(name,cb)` 先 `transformCallback(cb)` 拿数字 id，再
 *   `invoke('plugin:event|listen',{event,target,handler:id})` 取回 eventId；
 *   后端事件到达时对该 callback id 回传 `{id,event,payload}`；
 *   `unlisten` 走 `window.__TAURI_EVENT_PLUGIN_INTERNALS__.unregisterListener`
 *   再 `invoke('plugin:event|unlisten',{event,eventId})`。
 *
 * 因此替身按「invoke 命令分发 + transformCallback 回传」建模，而非假设一个
 * internals.event 子对象。这样 useEvent 的真实 listen/unlisten/事件投递路径都能在
 * jsdom 里跑通，业务侧无需 vi.mock 具体模块。普通命令用 mockTauriCommand 注册返回值。
 */

type InvokeArgs = Record<string, unknown>;

type CommandHandler = (args?: InvokeArgs) => unknown;

/** transformCallback 注册的回调：事件回调收 Event 形对象，Channel 收原始消息。 */
type InternalsCallback = (message: unknown) => void;

interface EventEnvelope {
  id: number;
  event: string;
  payload: unknown;
}

interface MockRuntime {
  handlers: Map<string, CommandHandler>;
  calls: { cmd: string; args: InvokeArgs | undefined }[];
  callbacks: Map<number, InternalsCallback>;
  callbackSeq: number;
  /** event 名 → (eventId → callback id)，对齐真实插件的监听登记。 */
  eventListeners: Map<string, Map<number, number>>;
  eventSeq: number;
}

let runtime: MockRuntime | null = null;

function buildRuntime(): MockRuntime {
  return {
    handlers: new Map(),
    calls: [],
    callbacks: new Map(),
    callbackSeq: 1,
    eventListeners: new Map(),
    eventSeq: 1,
  };
}

/** 事件命令的内建实现；普通业务命令交由 handlers 覆盖。 */
function handleEventPluginCommand(state: MockRuntime, cmd: string, args: InvokeArgs): unknown {
  switch (cmd) {
    case 'plugin:event|listen': {
      const eventName = String(args.event);
      const handlerId = Number(args.handler);
      const eventId = state.eventSeq;
      state.eventSeq += 1;
      const set = state.eventListeners.get(eventName) ?? new Map<number, number>();
      set.set(eventId, handlerId);
      state.eventListeners.set(eventName, set);
      return Promise.resolve(eventId);
    }
    case 'plugin:event|unlisten': {
      const eventName = String(args.event);
      const eventId = Number(args.eventId);
      state.eventListeners.get(eventName)?.delete(eventId);
      return Promise.resolve(null);
    }
    case 'plugin:event|emit':
    case 'plugin:event|emit_to':
      return Promise.resolve(null);
    default:
      return undefined;
  }
}

/** 安装替身到 window，按 Tauri 2 真实全局名挂载 internals 与事件插件对象。 */
export function installMockTauriRuntime(): void {
  const state = buildRuntime();
  runtime = state;

  const internals = {
    // 与 @tauri-apps/api/core 的 invoke(cmd,args,options) 对齐（options 测试用不到）。
    invoke: (cmd: string, args?: InvokeArgs): Promise<unknown> => {
      state.calls.push({ cmd, args });
      const builtin = handleEventPluginCommand(state, cmd, args ?? {});
      if (builtin !== undefined) {
        return Promise.resolve(builtin);
      }
      const handler = state.handlers.get(cmd);
      if (!handler) {
        // 未注册的命令给可诊断错误而非静默 undefined，逼测试显式声明依赖。
        return Promise.reject(new Error(`[mockTauri] no handler registered for command "${cmd}"`));
      }
      return Promise.resolve(handler(args ?? {}));
    },
    // core.js transformCallback：忽略 once（M0 事件用不到），登记并返回数字 id。
    transformCallback: (cb: InternalsCallback): number => {
      const id = state.callbackSeq;
      state.callbackSeq += 1;
      state.callbacks.set(id, cb);
      return id;
    },
    // Channel 清理路径（core.js Resource/Channel.cleanupCallback 会调）。
    unregisterCallback: (id: number): void => {
      state.callbacks.delete(id);
    },
    metadata: {
      currentWindow: { label: 'main' },
      currentWebview: { label: 'main' },
    },
  };

  // event.js 的 _unlisten 第一步调用这个全局；只做本地登记清理，随后仍走 invoke unlisten。
  const eventPluginInternals = {
    unregisterListener: (event: string, eventId: number): void => {
      state.eventListeners.get(event)?.delete(eventId);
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
}

/** 复位到一个干净的替身（清空命令、调用记录、监听、回调），afterEach 自动调用。 */
export function resetMockTauriRuntime(): void {
  installMockTauriRuntime();
}

function requireRuntime(): MockRuntime {
  if (!runtime) {
    throw new Error('[mockTauri] runtime not installed; did setup.ts run?');
  }
  return runtime;
}

/**
 * 注册一个 IPC 命令处理器。命令名用 Rust 侧蛇形名（如 'list_sessions'），
 * 与 bindings.ts 里 invoke 的第一个参数一致。事件插件内建命令不可覆盖。
 */
export function mockTauriCommand(cmd: string, handler: CommandHandler): void {
  requireRuntime().handlers.set(cmd, handler);
}

/** 读取某命令的调用记录（入参快照），用于断言组件确实发起了预期 IPC。 */
export function getTauriCalls(cmd: string): { cmd: string; args: InvokeArgs | undefined }[] {
  return requireRuntime().calls.filter((call) => call.cmd === cmd);
}

/**
 * 模拟后端向某事件频道推送 payload。按真实链路对每个监听 callback 回传
 * `{id,event,payload}` 信封，@tauri-apps/api/event 的 mapEvent 会解出 payload。
 */
export function emitTauriEvent(eventName: string, payload: unknown): void {
  const state = requireRuntime();
  const listeners = state.eventListeners.get(eventName);
  if (!listeners) {
    return;
  }
  // 拷贝一份，回调内可能 unlisten 改动原 Map。
  for (const [eventId, callbackId] of Array.from(listeners.entries())) {
    const cb = state.callbacks.get(callbackId);
    const envelope: EventEnvelope = { id: eventId, event: eventName, payload };
    cb?.(envelope);
  }
}
