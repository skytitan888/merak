// SPDX-License-Identifier: MIT

/**
 * 事件订阅 hook（E3S6）。
 *
 * 设计约定：
 * - 频道名与 payload 类型全部来自 tauri-specta 生成的 bindings，业务侧不手写事件字符串；
 * - effect cleanup 自动 `unlisten`，组件卸载/依赖变更不泄漏监听；
 * - 非 Tauri 环境（普通 `pnpm dev` 浏览器预览、Vitest 无桥）安全降级为 no-op，
 *   与 `lib/ipc` 的运行时探测保持同一判据，避免抛晦涩的内部错误；
 * - 回调经 ref 持有，监听器只在 `eventName` 变化时重建，回调闭包过期也能拿到最新值。
 */
import { useEffect, useRef } from 'react';

import { ipcEvents, isTauriRuntime } from '../ipc';
import type {
  ApprovalRequestEvent,
  AuditEventEvent,
  BoardStatusEvent,
  McpStatusEvent,
  StreamChunkEvent,
  StreamDoneEvent,
  StreamErrorEvent,
  TimelineEvent,
} from '../ipc';

/** 每个频道监听回调收到的 payload 类型映射（单一来源，新增频道后这里获得编译约束）。 */
export interface EventPayloadMap {
  approvalRequestEvent: ApprovalRequestEvent;
  auditEventEvent: AuditEventEvent;
  boardStatusEvent: BoardStatusEvent;
  mcpStatusEvent: McpStatusEvent;
  streamChunkEvent: StreamChunkEvent;
  streamDoneEvent: StreamDoneEvent;
  streamErrorEvent: StreamErrorEvent;
  timelineEvent: TimelineEvent;
}

/** 生成绑定里全部事件访问器的键；与 payload map 键集保持同一组频道。 */
type EventName = keyof EventPayloadMap;

/**
 * 订阅一个后端强类型事件。
 *
 * @param eventName 生成绑定中的事件访问器键（如 `'streamChunkEvent'`）。
 * @param onEvent   收到事件时的回调；回调变化不会重新建立监听。
 *
 * @example
 * useEvent('streamChunkEvent', (chunk) => appendDelta(chunk.sessionId, chunk.delta));
 */
export function useEvent<K extends EventName>(
  eventName: K,
  onEvent: (payload: EventPayloadMap[K]) => void
): void {
  // 始终指向最新回调，但不把它放进监听 effect 依赖，避免每次渲染都 unlisten/listen。
  // ref 的写入放在 effect 里（react-hooks 规则禁止渲染期写 ref）。
  const callbackRef = useRef(onEvent);
  useEffect(() => {
    callbackRef.current = onEvent;
  }, [onEvent]);

  useEffect(() => {
    // 浏览器/测试环境无原生桥：静默跳过，组件仍可在纯前端用 mock 驱动渲染。
    if (!isTauriRuntime()) {
      return undefined;
    }

    // 生成的访问器是按频道区分的联合类型，泛型 K 下无法直接精确收窄；
    // 经 unknown 收敛到本 hook 实际使用的最小监听形状（只依赖 listen + payload）。
    type Listener = (cb: (event: { payload: EventPayloadMap[K] }) => void) => Promise<() => void>;
    const accessor = ipcEvents[eventName] as unknown as { listen: Listener };

    let unlisten: (() => void) | undefined;
    let cancelled = false;

    accessor
      .listen((event) => {
        callbackRef.current(event.payload);
      })
      .then((dispose) => {
        // 竞态保护：effect 已清理后才 resolve 的监听立即注销，不残留。
        if (cancelled) {
          dispose();
        } else {
          unlisten = dispose;
        }
      })
      .catch((err: unknown) => {
        // 监听失败不应让整棵 React 树崩溃；E1S6 日志底座接入后改为统一上报。
        console.error(`[useEvent] failed to listen to ${String(eventName)}`, err);
      });

    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, [eventName]);
}
