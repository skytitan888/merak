/**
 * timeline 状态 hook（E4S6）。
 *
 * 数据入口只有一个 `ingest`：真实频道经 useEvent('timelineEvent') 进来，mock 演示经
 * emitMockTimeline 进来，两者都先 parseTimelineNode 容错解析、按 sessionId 过滤后 upsert。
 * 会话切换时节点整体清空（key 由组件用 key={sessionId} 重挂，双保险避免串会话残留）。
 *
 * react-hooks 纪律：effect 体内不做同步 setState；事件回调（异步路径）里的 setState 合规。
 */
import { useCallback, useEffect, useRef, useState } from 'react';

import { useEvent } from '../../lib/events/useEvent';
import type { TimelineEvent } from '../../lib/ipc';
import { emitMockTimeline } from './mockTimeline';
import { parseTimelineNode, upsertTimelineNode, type TimelineNode } from './types';

export interface UseTimelineResult {
  nodes: TimelineNode[];
  /** 是否正在播放 mock 演示（控制按钮 loading/禁用）。 */
  mockRunning: boolean;
  /** 播放一段 mock timeline；再次调用会先取消上一段。 */
  runMock: () => void;
  /** 手动清空当前会话节点（折叠面板的重置动作）。 */
  clear: () => void;
}

export function useTimeline(sessionId: string): UseTimelineResult {
  const [nodes, setNodes] = useState<TimelineNode[]>([]);
  const [mockRunning, setMockRunning] = useState(false);
  const cancelMockRef = useRef<(() => void) | null>(null);

  const ingest = useCallback(
    (event: TimelineEvent): void => {
      const node = parseTimelineNode(event.nodeJson, sessionId);
      if (!node) return;
      setNodes((prev) => upsertTimelineNode(prev, node));
    },
    [sessionId]
  );

  // 真实后端频道（M0 无发射点，M1 接上后零改动生效）。
  useEvent('timelineEvent', ingest);

  // 卸载时取消尚未触发的 mock 定时器。
  useEffect(() => {
    return () => {
      cancelMockRef.current?.();
    };
  }, []);

  const runMock = useCallback(() => {
    cancelMockRef.current?.();
    setNodes([]);
    setMockRunning(true);
    const cancelSteps = emitMockTimeline(sessionId, (event) => {
      ingest(event);
    });
    // mock 脚本总时长 = 节点数 × 2 × 步进；结束后复位播放态。
    const totalMs = 4 * 2 * 650;
    const doneTimer = window.setTimeout(() => setMockRunning(false), totalMs + 50);
    // 组合清理：既要取消未触发的步骤定时器，也要取消播放态复位定时器。
    cancelMockRef.current = () => {
      cancelSteps();
      window.clearTimeout(doneTimer);
    };
  }, [ingest, sessionId]);

  const clear = useCallback(() => {
    cancelMockRef.current?.();
    setMockRunning(false);
    setNodes([]);
  }, []);

  return { nodes, mockRunning, runMock, clear };
}
