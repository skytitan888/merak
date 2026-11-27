// SPDX-License-Identifier: MIT

/**
 * MCP server 表单状态 hook（E5S4）。
 *
 * 承载创建/编辑对话框的受控表单：id/显示名/命令/参数（空格分词）/非敏感 env/密钥变量。
 * 后端强约束：secretEnvKeys 与 secretEnvValues 的键集必须完全一致，故每个密钥变量都带一个
 * 明文输入（值只进保险库、绝不回读）；编辑态不回填值，留空表示"不修改该密钥"由后端语义承接，
 * M0 简化为编辑时要求重新填写全部密钥（与 create 同一校验路径，避免半更新歧义）。
 */
import { useCallback, useMemo, useState } from 'react';

import { useI18n } from '../../lib/i18n';
import { ipc, isTauriRuntime } from '../../lib/ipc';
import type { McpServerInput, McpServerView } from '../../lib/ipc';

export interface ServerFormValues {
  id: string;
  displayName: string;
  command: string;
  /** 单个文本框，按空白切分成 args。 */
  argsText: string;
  /** 每行一个 KEY=VALUE 的非敏感环境变量。 */
  envText: string;
  /** 每行一个 KEY=VALUE 的密钥（值只写保险库）。 */
  secretsText: string;
}

export interface ServerFormErrors {
  id?: string;
  displayName?: string;
  command?: string;
  envText?: string;
  secretsText?: string;
}

export type SubmitOutcome = { ok: true } | { ok: false; message: string };

const EMPTY_VALUES: ServerFormValues = {
  id: '',
  displayName: '',
  command: '',
  argsText: '',
  envText: '',
  secretsText: '',
};

/** 解析 "KEY=VALUE" 多行文本为表；返回首个格式错误的行号（1 基），全合法返回 null。 */
function parseKeyValueLines(text: string): { map: Record<string, string>; badLine: number | null } {
  const map: Record<string, string> = {};
  let badLine: number | null = null;
  text
    .split('\n')
    .map((line) => line.trim())
    .filter((line) => line.length > 0)
    .forEach((line, index) => {
      const eq = line.indexOf('=');
      if (eq <= 0) {
        badLine ??= index + 1;
        return;
      }
      const key = line.slice(0, eq).trim();
      const value = line.slice(eq + 1);
      if (key.length === 0) {
        badLine ??= index + 1;
        return;
      }
      map[key] = value;
    });
  return { map, badLine };
}

function splitArgs(text: string): string[] {
  return text
    .trim()
    .split(/\s+/)
    .filter((token) => token.length > 0);
}

export function useServerForm(existing?: McpServerView) {
  const { t } = useI18n();
  const initial: ServerFormValues = useMemo(() => {
    if (!existing) return { ...EMPTY_VALUES };
    return {
      id: existing.id,
      displayName: existing.displayName,
      command: existing.command,
      argsText: existing.args.join(' '),
      // 读模型不含 env/密钥明文，编辑态留空，由用户重新填写。
      envText: '',
      secretsText: '',
    };
  }, [existing]);

  const [values, setValues] = useState<ServerFormValues>(initial);
  const [errors, setErrors] = useState<ServerFormErrors>({});
  const [submitting, setSubmitting] = useState(false);

  const patch = useCallback((field: keyof ServerFormValues, value: string) => {
    setValues((prev) => ({ ...prev, [field]: value }));
  }, []);

  const reset = useCallback(() => {
    setValues(initial);
    setErrors({});
  }, [initial]);

  const validate = useCallback((): ServerFormErrors => {
    const next: ServerFormErrors = {};
    if (!values.id.trim()) next.id = t('mcp.form.error.idRequired');
    else if (!/^[a-zA-Z0-9][a-zA-Z0-9._-]*$/.test(values.id.trim()))
      next.id = t('mcp.form.error.idPattern');
    if (!values.displayName.trim()) next.displayName = t('mcp.form.error.displayNameRequired');
    if (!values.command.trim()) next.command = t('mcp.form.error.commandRequired');
    const env = parseKeyValueLines(values.envText);
    if (env.badLine !== null)
      next.envText = t('mcp.form.error.keyValueLine', { line: String(env.badLine) });
    const secrets = parseKeyValueLines(values.secretsText);
    if (secrets.badLine !== null)
      next.secretsText = t('mcp.form.error.keyValueLine', { line: String(secrets.badLine) });
    return next;
  }, [t, values]);

  const submit = useCallback(async (): Promise<SubmitOutcome> => {
    if (!isTauriRuntime()) {
      return { ok: false, message: 'Native bridge unavailable. Run `pnpm tauri:dev`.' };
    }
    const found = validate();
    setErrors(found);
    if (Object.keys(found).length > 0) {
      return { ok: false, message: t('mcp.form.error.invalid') };
    }

    const env = parseKeyValueLines(values.envText).map;
    const secrets = parseKeyValueLines(values.secretsText).map;
    const secretEnvKeys = Object.keys(secrets);
    const input: McpServerInput = {
      id: values.id.trim(),
      displayName: values.displayName.trim(),
      command: values.command.trim(),
      args: splitArgs(values.argsText),
      env: Object.keys(env).length > 0 ? env : null,
      secretEnvKeys,
      secretEnvValues: secretEnvKeys.length > 0 ? secrets : null,
    };

    setSubmitting(true);
    try {
      if (existing) {
        await ipc.updateMcpServer(input);
      } else {
        await ipc.createMcpServer(input);
      }
      return { ok: true };
    } catch (e) {
      const appError = e as { code?: string; message?: string };
      return { ok: false, message: appError.message ?? appError.code ?? String(e) };
    } finally {
      setSubmitting(false);
    }
  }, [existing, t, validate, values]);

  return { values, errors, submitting, patch, reset, submit };
}
