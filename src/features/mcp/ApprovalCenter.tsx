// SPDX-License-Identifier: MIT

/**
 * 全局审批中心（M1S11）：把 M1S16 的待决审批数据流接到硬暂停弹窗。
 *
 * 单一实例挂在 App 根部，任何路由下出现硬暂停都能弹出。后端列表已按 request_id
 * 排序（确定性 FIFO），这里只取队首一次裁决一个，其余在注册表中等待，弹窗关闭后自然递补。
 * 非 Tauri 环境（浏览器预览/单测无 IPC 命令）pending 恒空，组件不渲染弹窗。
 */
import { useMemo } from 'react';

import { useI18n } from '../../lib/i18n';
import type { AppError, PolicyDecision } from '../../lib/ipc';
import { localizeMcpError } from './mcpErrors';
import { ApprovalDialog } from './ApprovalDialog';
import { useApprovals } from './useApprovals';

export function ApprovalCenter(): React.JSX.Element | null {
  const { t } = useI18n();
  const { pending, busyId, grantBusy, actionError, resolve, grantTool } = useApprovals();

  // 队首即当前唯一可裁决请求；useMemo 避免每次渲染重建对象导致弹窗无谓重挂载。
  const current = pending[0] ?? null;
  const busy = current !== null && busyId === current.requestId;

  // actionError 是 describeError 收敛出的字符串，尝试从中识别稳定码并本地化，否则原样展示。
  const error = useMemo(() => {
    if (!actionError) return null;
    const codeMatch = /^([a-z0-9_]+\.[a-z0-9_.]+)/.exec(actionError);
    const code = codeMatch?.[1];
    if (code) {
      const localized = localizeMcpError({ code, message: actionError } satisfies AppError);
      if (localized) {
        const text = localized.code
          ? t(localized.textKey, { code: localized.code })
          : t(localized.textKey);
        return `${text} ${t(localized.actionKey)}`;
      }
    }
    return actionError;
  }, [actionError, t]);

  if (!current) return null;

  const handleResolve = (decision: PolicyDecision): void => {
    void resolve(current.requestId, decision);
  };

  // 「始终允许」：先把该工具写入 trusted_tools，成功后本次仍按 allow 放行；
  // 授权失败（actionError 已本地化展示）则不提交裁决，弹窗保持打开让用户改选。
  const handleGrantAlways = (): void => {
    void (async () => {
      const granted = await grantTool(current.serverId, current.tool);
      if (granted) {
        await resolve(current.requestId, 'allow');
      }
    })();
  };

  return (
    <ApprovalDialog
      approval={current}
      busy={busy}
      grantBusy={grantBusy}
      error={error}
      onResolve={handleResolve}
      onGrantAlways={handleGrantAlways}
    />
  );
}
