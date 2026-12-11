// SPDX-License-Identifier: MIT

/**
 * IPC 唯一入口（E3S1）。
 *
 * 约定：
 * - 业务代码只从这里 import，不直接 import 生成的 bindings.ts，也不手写 invoke 字符串；
 * - bindings.ts 由 tauri-specta 在 `cargo build/test`（debug）时自动生成，禁止手改，
 *   且不参与 ESLint/Prettier（生成器输出含 type 别名与内部断言）；
 * - 类型随 Rust DTO 单一来源，Rust 改契约 → 重新生成 → TS 编译期即可发现漂移。
 *
 * 运行时探测：`@tauri-apps/api` 在普通浏览器/Vite 预览里 `window.__TAURI_INTERNALS__`
 * 不存在，直接调用会抛晦涩错误。这里集中给一条可诊断的提示。
 */
import { commands, events } from './bindings';

// 生成绑定的类型按命名空间再导出，供 UI 层标注 props/state 使用。
export type {
  AppConfig,
  AppError,
  ApprovalMode,
  ThemePreference,
  TrustedToolGrant,
  PrivacyToggleInput,
  ProviderKind,
  ProviderInfo,
  ProviderInput,
  ProviderModel,
  ConnectionTestResult,
  MessageRole,
  ChatMessage,
  MessagePage,
  MessagePageInput,
  SessionArchiveScopeDto,
  SessionSummary,
  McpServerStatus,
  McpServerConfig,
  McpServerInput,
  McpTool,
  McpServerView,
  McpStatusItem,
  McpToolCallResult,
  LocalGrantView,
  LocalGrantInput,
  PendingApproval,
  AuditAction,
  PolicyDecision,
  AuditEvent,
  AuditEventEvent,
  AuditQueryFilter,
  AuditExportResult,
  SecretWrite,
  StreamChunkEvent,
  StreamDoneEvent,
  StreamErrorEvent,
  TimelineEvent,
  ApprovalRequestEvent,
  McpStatusEvent,
  CheckpointDetail,
  CheckpointSummary,
  RollbackResult,
  DirectorySnapshotSummary,
  DirectoryRollbackResult,
  RunCheckpointDetail,
  RunCheckpointSummary,
  RunRollbackResult,
  BoardCounts,
  BoardRun,
  BoardRunStatus,
  BoardSnapshot,
  BoardStatusEvent,
} from './bindings';

/** 是否运行在 Tauri WebView 内（具备原生 IPC 桥）。 */
export function isTauriRuntime(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

function assertTauriRuntime(method: string): void {
  if (!isTauriRuntime()) {
    throw new Error(
      `IPC.${method} called outside the Tauri runtime. ` +
        'Run via `pnpm tauri:dev`; plain `pnpm dev` has no native bridge.'
    );
  }
}

// 生成命令的统一函数形状：任意入参、返回 Promise（具体类型仍由生成绑定逐个提供）。
type BoundCommand = (...args: never[]) => Promise<unknown>;

/**
 * 命令代理：每个方法先做运行时探测再转发到生成的强类型 command。
 * 仅在此处做一次受控类型断言（unknown 边界收敛），对外保留 `typeof commands` 的精确签名，
 * 业务侧调用仍获得参数与返回值的完整类型推导，不引入 any。
 */
export const ipc: typeof commands = new Proxy(commands, {
  get(target, prop: keyof typeof commands) {
    const fn = target[prop] as BoundCommand;
    return (...args: unknown[]): Promise<unknown> => {
      assertTauriRuntime(prop);
      return fn(...(args as never[]));
    };
  },
});

/**
 * 事件访问器原样导出（listen/once/emit/emitTo），类型由生成绑定提供。
 * 监听动作本身在非 Tauri 环境才会失败，需要时调用方先用 isTauriRuntime() 预判。
 */
export const ipcEvents = events;
