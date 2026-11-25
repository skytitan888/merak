/**
 * timeline 状态 hook（M1S8 起接真实 Rust 发射点）。
 *
 * 数据入口只有一个 `ingest`：真实频道经 useEvent('timelineEvent') 进来，先 parseTimelineNode
 * 容错解析、按 sessionId 过滤后 upsert。会话切换时节点整体清空（组件用 key={sessionId}
 * 重挂，双保险避免串会话残留）。M0 的 mockTimeline 演示脚本已随 M1S8 删除——
 * 节点由 McpHub::call_tool 经 core::timeline::TimelineEmitter 真实发射。
 *
 * react-hooks 纪律：effect 体内不做同步 setState；事件回调（异步路径）里的 setState 合规。
 */
import { useCallback, useState } from 'react';

import { useEvent } from '../../lib/events/useEvent';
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

  // 真实后端频道：M1S8 起由 Rust 侧 TimelineEmitter 经 timeline-event 发射。
  useEvent('timelineEvent', ingest);

  const clear = useCallback(() => {
    setNodes([]);
  }, []);

  return { nodes, clear };
}
