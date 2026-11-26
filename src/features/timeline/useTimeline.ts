// SPDX-License-Identifier: MIT

/**
 * timeline 状态 hook（M1S8 起接真实 Rust 发射点，M1S9 起挂载即重放历史）。
 *
 * 两条入口共用同一个 upsert 收口：
 * - 历史重放：挂载时调 `ipc.listTimelineNodes(sessionId)` 拉回 node_json 字符串数组，
 *   用与实时事件相同的零信任 parseTimelineNode 解析（脏数据丢弃），灌进 nodes。
 * - 实时事件：真实频道经 useEvent('timelineEvent') 进来，先 parseTimelineNode 容错解析、
 *   按 sessionId 过滤后 upsert。
 * 会话切换时组件用 key={sessionId} 重挂，节点整体清空，双保险避免串会话残留。
 *
 * react-hooks 纪律：effect 体内不做同步 setState；load 的状态更新都在 await 之后（异步路径），
 * cancelled 守卫避免卸载后落地。非 Tauri 环境（纯前端单测/mock）静默跳过 IPC，仅保留事件通道。
 */
import { useCallback, useEffect, useState } from 'react';

import { useEvent } from '../../lib/events/useEvent';
import { ipc, isTauriRuntime } from '../../lib/ipc';
import type { TimelineEvent } from '../../lib/ipc';
import { parseTimelineNode, upsertTimelineNode, type TimelineNode } from './types';

export interface UseTimelineResult {
  nodes: TimelineNode[];
  /** 手动清空当前会话节点（折叠面板的重置动作）。 */
  clear: () => void;
}

export function useTimeline(sessionId: string): UseTimelineResult {
  const [nodes, setNodes] = useState<TimelineNode[]>([]);

  const ingest = useCallback(
    (event: TimelineEvent): void => {
      const node = parseTimelineNode(event.nodeJson, sessionId);
      if (!node) return;
      setNodes((prev) => upsertTimelineNode(prev, node));
    },
    [sessionId]
  );

  // 挂载重放：拉取该会话已持久化的历史节点（M1S9），与实时事件走同一解析/合并路径。
  useEffect(() => {
    if (!isTauriRuntime()) return;
    let cancelled = false;

    async function loadHistory(): Promise<void> {
      try {
        const rawList = await ipc.listTimelineNodes(sessionId);
        if (cancelled) return;
        const restored = rawList
          .map((raw) => parseTimelineNode(raw, sessionId))
          .filter((node): node is TimelineNode => node !== null);
        if (restored.length === 0) return;
        setNodes((prev) => restored.reduce((acc, node) => upsertTimelineNode(acc, node), prev));
      } catch {
        // 历史重放失败不阻断实时事件通道；面板仍可接收后续节点。
      }
    }

    void loadHistory();
    return () => {
      cancelled = true;
    };
  }, [sessionId]);

  // 真实后端频道：M1S8 起由 Rust 侧 TimelineEmitter 经 timeline-event 发射。
  useEvent('timelineEvent', ingest);

  const clear = useCallback(() => {
    setNodes([]);
  }, []);

  return { nodes, clear };
}
