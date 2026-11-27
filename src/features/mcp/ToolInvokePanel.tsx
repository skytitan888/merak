// SPDX-License-Identifier: MIT

/**
 * 单个 MCP 工具的手动调试面板（E5S4 卡片②，M0 仅调试用途）。
 * 自包含折叠态：默认只渲染"手动调试"开关，展开后才挂载参数编辑器，避免工具多时的无效 state。
 * 参数模板从工具 inputSchema 的 properties 推导；调用走 callMcpTool（arguments_json 字符串契约），
 * 结果区分 IPC 失败（alert）与工具语义错误（isToolError，warning 展示但仍是一次成功往返）。
 */
import { useState } from 'react';

import { Badge, Button } from '../../components/ui';
import { useI18n } from '../../lib/i18n';
import { ipc, isTauriRuntime } from '../../lib/ipc';
import type { McpTool, McpToolCallResult } from '../../lib/ipc';

interface ToolInvokePanelProps {
  serverId: string;
  tool: McpTool;
}

/** 按 JSON Schema properties 生成一份可编辑的参数模板；无 schema 或解析失败回退空对象。 */
function buildDefaultArgs(inputSchema: string): string {
  try {
    const schema = JSON.parse(inputSchema) as { properties?: Record<string, { type?: string }> };
    const props = schema.properties;
    if (!props || typeof props !== 'object') return '{}';
    const template: Record<string, unknown> = {};
    for (const [key, def] of Object.entries(props)) {
      const typeName = def?.type;
      if (typeName === 'number' || typeName === 'integer') template[key] = 0;
      else if (typeName === 'boolean') template[key] = false;
      else if (typeName === 'array') template[key] = [];
      else if (typeName === 'object') template[key] = {};
      else template[key] = '';
    }
    return JSON.stringify(template, null, 2);
  } catch {
    return '{}';
  }
}

export function ToolInvokePanel({ serverId, tool }: ToolInvokePanelProps): React.JSX.Element {
  const { t } = useI18n();
  const [open, setOpen] = useState(false);
  const [argsText, setArgsText] = useState(() => buildDefaultArgs(tool.inputSchema));
  const [calling, setCalling] = useState(false);
  const [result, setResult] = useState<McpToolCallResult | null>(null);
  const [error, setError] = useState<string | null>(null);

  const handleInvoke = (): void => {
    if (!isTauriRuntime()) {
      setError('Native bridge unavailable. Run `pnpm tauri:dev`.');
      return;
    }
    // 后端要求 arguments 必须是 Value::Object；客户端先把数组/原始值/非法 JSON 挡掉。
    let parsed: unknown;
    try {
      parsed = JSON.parse(argsText);
    } catch {
      setError(t('mcp.invoke.invalidJson'));
      return;
    }
    if (typeof parsed !== 'object' || parsed === null || Array.isArray(parsed)) {
      setError(t('mcp.invoke.notObject'));
      return;
    }

    setCalling(true);
    setError(null);
    setResult(null);
    ipc
      .callMcpTool(serverId, tool.name, argsText, null)
      .then((outcome) => setResult(outcome))
      .catch((e: unknown) => {
        const appError = e as { code?: string; message?: string };
        setError(appError.message ?? appError.code ?? String(e));
      })
      .finally(() => setCalling(false));
  };

  return (
    <div className="mk-mcp-invoke">
      <button
        type="button"
        className="mk-mcp-invoke__toggle"
        onClick={() => setOpen((v) => !v)}
        aria-expanded={open}
      >
        {open ? t('mcp.invoke.collapse') : t('mcp.invoke.expand')}
      </button>

      {open ? (
        <div className="mk-mcp-invoke__body">
          <label className="mk-mcp-invoke__label" htmlFor={`args-${serverId}-${tool.name}`}>
            {t('mcp.invoke.argsLabel')}
          </label>
          <textarea
            id={`args-${serverId}-${tool.name}`}
            className="mk-mcp-form__textarea mk-mcp-invoke__editor"
            value={argsText}
            onChange={(e) => setArgsText(e.target.value)}
            rows={Math.min(10, Math.max(3, argsText.split('\n').length))}
            spellCheck={false}
            aria-busy={calling}
          />
          <div className="mk-mcp-invoke__actions">
            <Button
              size="sm"
              variant="primary"
              onClick={handleInvoke}
              loading={calling}
              loadingLabel={t('mcp.invoke.calling')}
            >
              {t('mcp.invoke.call')}
            </Button>
          </div>

          {error ? (
            <p className="mk-mcp-invoke__error" role="alert">
              {error}
            </p>
          ) : null}

          {result ? (
            <div className="mk-mcp-invoke__result" role="status" aria-live="polite">
              <div className="mk-mcp-invoke__result-head">
                <span className="mk-mcp-invoke__result-title">{t('mcp.invoke.resultTitle')}</span>
                {result.isToolError ? (
                  <Badge tone="warning">{t('mcp.invoke.toolError')}</Badge>
                ) : (
                  <Badge tone="success">{t('mcp.invoke.success')}</Badge>
                )}
              </div>
              <pre
                className={`mk-mcp-invoke__output${result.isToolError ? ' mk-mcp-invoke__output--error' : ''}`}
              >
                {result.text}
              </pre>
            </div>
          ) : null}
        </div>
      ) : null}
    </div>
  );
}
