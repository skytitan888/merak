/**
 * timeline mock 事件（E4S6）。
 *
 * Rust 侧的 `timeline-event` 频道在 M0 是占位（E3S6 已建频道但无发射点，真实节点 M1 定型）。
 * 为在纯前端验证节点结构与折叠 UI，这里产出与后端 payload 同形的 TimelineEvent：
 * `{ sessionId, nodeJson }`，nodeJson 是序列化后的节点。useTimeline 对 mock 与真实事件
 * 走同一条解析/upsert 路径，M1 接上真实发射点时本文件可整体删除而不动组件。
 */
import type { TimelineEvent } from '../../lib/ipc';
import type { TimelineNode, TimelineNodeKind } from './types';

/** 演示脚本里每个节点的静态描述。 */
interface MockNodeSpec {
  kind: TimelineNodeKind;
  title: string;
  source: string;
  detail?: string;
}

const MOCK_NODE_SPECS: readonly MockNodeSpec[] = [
  {
    kind: 'plan',
    title: '拆解任务并规划步骤',
    source: 'mock',
    detail: '规划器把用户请求拆为 4 个可执行步骤，先取证再调用工具。',
  },
  {
    kind: 'tool',
    title: '调用 filesystem 工具读取目录',
    source: 'mock',
    detail: 'tools/call · name=list_directory · args={ "path": "." }',
  },
  {
    kind: 'observation',
    title: '观察工具返回并核对结果',
    source: 'mock',
    detail: '返回 12 个条目，无权限错误；与规划中的预期一致。',
  },
  {
    kind: 'artifact',
    title: '生成本次任务产物摘要',
    source: 'mock',
    detail: '产物：目录清单 markdown，已就绪供内联查看（M1 接产物标签）。',
  },
];

/** 单步演示节奏（毫秒）：running→done 之间留出可观察的运行态。 */
const STEP_INTERVAL_MS = 650;

function toEvent(node: TimelineNode): TimelineEvent {
  return { sessionId: node.sessionId, nodeJson: JSON.stringify(node) };
}

/**
 * 顺序发射一段完整的 mock timeline。
 *
 * 每个节点先发 running 再发 done（最后一个节点演示 error→done 之外的常规路径，全部成功），
 * 调用方拿到的是与真实频道同形的事件流。定时器在卸载时由返回的 cancel 清理。
 *
 * @returns cancel 函数，取消尚未发射的后续事件
 */
export function emitMockTimeline(
  sessionId: string,
  emit: (event: TimelineEvent) => void
): () => void {
  const base = Date.now();
  const timers: number[] = [];
  let step = 0;

  MOCK_NODE_SPECS.forEach((spec, index) => {
    const id = `mock-node-${index + 1}`;
    const startedAt = base + index * STEP_INTERVAL_MS * 2;

    const runningNode: TimelineNode = {
      id,
      sessionId,
      kind: spec.kind,
      status: 'running',
      title: spec.title,
      seq: index,
      startedAt,
      durationMs: 0,
      source: spec.source,
      ...(spec.detail ? { detail: spec.detail } : {}),
    };
    const doneNode: TimelineNode = {
      ...runningNode,
      status: 'done',
      durationMs: STEP_INTERVAL_MS,
    };

    timers.push(window.setTimeout(() => emit(toEvent(runningNode)), step * STEP_INTERVAL_MS));
    step += 1;
    timers.push(window.setTimeout(() => emit(toEvent(doneNode)), step * STEP_INTERVAL_MS));
    step += 1;
  });

  return () => {
    timers.forEach((timer) => window.clearTimeout(timer));
  };
}
