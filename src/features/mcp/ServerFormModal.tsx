// SPDX-License-Identifier: MIT

/**
 * MCP server 创建/编辑对话框（E5S4）。
 * 受控 Modal：open/onClose 由父级管理；提交成功后父级刷新列表并关闭。
 * 编辑态锁定 id（后端以 id 为主键），密钥不回读明文，需重新填写。
 */
import { useEffect } from 'react';

import { Button, Input, Modal } from '../../components/ui';
import { useI18n } from '../../lib/i18n';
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
  const { t } = useI18n();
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
      title={
        isEdit ? t('mcp.form.titleEdit', { id: existing?.id ?? '' }) : t('mcp.form.titleCreate')
      }
      footer={
        <>
          <Button variant="tertiary" onClick={onClose} disabled={submitting}>
            {t('common.cancel')}
          </Button>
          <Button
            variant="primary"
            onClick={handleSave}
            loading={submitting}
            loadingLabel={t('mcp.form.saving')}
          >
            {t('mcp.form.save')}
          </Button>
        </>
      }
    >
      <div className="mk-mcp-form">
        <Input
          label={t('mcp.form.idLabel')}
          value={values.id}
          onChange={(e) => patch('id', e.target.value)}
          {...(errors.id ? { error: errors.id } : {})}
          disabled={isEdit}
          placeholder={t('mcp.form.idPlaceholder')}
          autoComplete="off"
        />
        <Input
          label={t('mcp.form.displayNameLabel')}
          value={values.displayName}
          onChange={(e) => patch('displayName', e.target.value)}
          {...(errors.displayName ? { error: errors.displayName } : {})}
          placeholder={t('mcp.form.displayNamePlaceholder')}
          autoComplete="off"
        />
        <Input
          label={t('mcp.form.commandLabel')}
          value={values.command}
          onChange={(e) => patch('command', e.target.value)}
          {...(errors.command ? { error: errors.command } : {})}
          placeholder={t('mcp.form.commandPlaceholder')}
          autoComplete="off"
        />
        <Input
          label={t('mcp.form.argsLabel')}
          value={values.argsText}
          onChange={(e) => patch('argsText', e.target.value)}
          placeholder={t('mcp.form.argsPlaceholder')}
          autoComplete="off"
        />

        <div className="mk-mcp-form__field">
          <label className="mk-mcp-form__label" htmlFor="mcp-env">
            {t('mcp.form.envLabel')}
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
            {t('mcp.form.secretsLabel')}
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
              {isEdit ? t('mcp.form.hintEdit') : t('mcp.form.hintCreate')}
            </p>
          )}
        </div>
      </div>
    </Modal>
  );
}
