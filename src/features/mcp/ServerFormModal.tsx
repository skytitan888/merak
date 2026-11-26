// SPDX-License-Identifier: MIT

/**
 * MCP server 创建/编辑对话框（E5S4）。
 * 受控 Modal：open/onClose 由父级管理；提交成功后父级刷新列表并关闭。
 * 编辑态锁定 id（后端以 id 为主键），密钥不回读明文，需重新填写。
 */
import { useEffect } from 'react';

import { Button, Input, Modal } from '../../components/ui';
import type { McpServerView } from '../../lib/ipc';
import { useServerForm } from './useServerForm';
import './mcp.css';

interface ServerFormModalProps {
  open: boolean;
  onClose: () => void;
  onSaved: () => void;
  /** 传入即编辑模式，省略即创建模式。 */
  existing?: McpServerView;
}

export function ServerFormModal({ open, onClose, onSaved, existing }: ServerFormModalProps) {
  const { values, errors, submitting, patch, reset, submit } = useServerForm(existing);
  const isEdit = Boolean(existing);

  // 每次打开重置到初始值（切换不同 server 编辑时也能拿到正确初值）。
  useEffect(() => {
    if (open) reset();
  }, [open, reset]);

  const handleSave = (): void => {
    void submit().then((outcome) => {
      if (outcome.ok) {
        onSaved();
        onClose();
      }
    });
  };

  return (
    <Modal
      open={open}
      onClose={onClose}
      title={isEdit ? `编辑 server · ${existing?.id ?? ''}` : '新增 MCP server'}
      footer={
        <>
          <Button variant="tertiary" onClick={onClose} disabled={submitting}>
            取消
          </Button>
          <Button variant="primary" onClick={handleSave} loading={submitting} loadingLabel="保存中">
            保存
          </Button>
        </>
      }
    >
      <div className="mk-mcp-form">
        <Input
          label="Server ID"
          value={values.id}
          onChange={(e) => patch('id', e.target.value)}
          {...(errors.id ? { error: errors.id } : {})}
          disabled={isEdit}
          placeholder="例如 fetch"
          autoComplete="off"
        />
        <Input
          label="显示名"
          value={values.displayName}
          onChange={(e) => patch('displayName', e.target.value)}
          {...(errors.displayName ? { error: errors.displayName } : {})}
          placeholder="例如 Fetch Server"
          autoComplete="off"
        />
        <Input
          label="启动命令"
          value={values.command}
          onChange={(e) => patch('command', e.target.value)}
          {...(errors.command ? { error: errors.command } : {})}
          placeholder="例如 uvx"
          autoComplete="off"
        />
        <Input
          label="参数（空格分隔）"
          value={values.argsText}
          onChange={(e) => patch('argsText', e.target.value)}
          placeholder="例如 mcp-server-fetch --help"
          autoComplete="off"
        />

        <div className="mk-mcp-form__field">
          <label className="mk-mcp-form__label" htmlFor="mcp-env">
            非敏感环境变量（每行 KEY=VALUE）
          </label>
          <textarea
            id="mcp-env"
            className="mk-mcp-form__textarea"
            value={values.envText}
            onChange={(e) => patch('envText', e.target.value)}
            rows={3}
            spellCheck={false}
            placeholder={'API_BASE=https://example.com\nTIMEOUT=30'}
          />
          {errors.envText ? <p className="mk-mcp-form__error">{errors.envText}</p> : null}
        </div>

        <div className="mk-mcp-form__field">
          <label className="mk-mcp-form__label" htmlFor="mcp-secrets">
            密钥环境变量（每行 KEY=VALUE，值只存系统保险库）
          </label>
          <textarea
            id="mcp-secrets"
            className="mk-mcp-form__textarea"
            value={values.secretsText}
            onChange={(e) => patch('secretsText', e.target.value)}
            rows={3}
            spellCheck={false}
            placeholder="GITHUB_TOKEN=ghp_xxx"
          />
          {errors.secretsText ? (
            <p className="mk-mcp-form__error">{errors.secretsText}</p>
          ) : (
            <p className="mk-mcp-form__hint">
              {isEdit
                ? '编辑模式下密钥不回显，需重新填写全部密钥变量。'
                : '变量名与值一一对应，缺失或多余都会被后端拒绝。'}
            </p>
          )}
        </div>
      </div>
    </Modal>
  );
}
