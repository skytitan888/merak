// SPDX-License-Identifier: MIT

/**
 * 数据与隐私设置视图（M1S31，E2S4 五层骨架的 privacy 分区真实实现）。
 *
 * 两个合规开关默认全关（本地优先、默认不进训练），经 usePrivacySettings 写 AppConfig，
 * 后端在写成功后落 config_update 审计。开关用 ARIA switch（Toggle），状态不只靠颜色表达；
 * 打开任一开关都给出风险说明。五态：loading 骨架 / error 错误态 / ready 表单。
 */
import { ErrorState, SkeletonText, Toggle } from '../../components/ui';
import { usePrivacySettings } from './usePrivacySettings';
import './privacy.css';

interface ToggleRowProps {
  checked: boolean;
  disabled: boolean;
  onChange: (next: boolean) => void;
  title: string;
  description: string;
  ariaLabel: string;
  describedBy: string;
}

function ToggleRow({
  checked,
  disabled,
  onChange,
  title,
  description,
  ariaLabel,
  describedBy,
}: ToggleRowProps): React.JSX.Element {
  return (
    <div className="mk-privacy__row">
      <div className="mk-privacy__row-text">
        <h3 className="mk-privacy__row-title">{title}</h3>
        <p id={describedBy} className="mk-privacy__row-desc">
          {description}
        </p>
      </div>
      <Toggle
        checked={checked}
        onChange={onChange}
        ariaLabel={ariaLabel}
        describedBy={describedBy}
        disabled={disabled}
      />
    </div>
  );
}

export function PrivacySettingsView(): React.JSX.Element {
  const {
    state,
    error,
    dataEgressEnabled,
    modelTrainingEnabled,
    saving,
    saveError,
    clearSaveError,
    setToggle,
  } = usePrivacySettings();

  if (state === 'loading') {
    return (
      <div className="mk-privacy" aria-busy="true">
        <SkeletonText lines={6} />
      </div>
    );
  }

  if (state === 'error') {
    return (
      <div className="mk-privacy">
        <ErrorState title="隐私设置加载失败" {...(error ? { diagnostic: error } : {})} />
      </div>
    );
  }

  return (
    <div className="mk-privacy">
      <header className="mk-privacy__header">
        <h2 className="mk-privacy__title">数据与隐私</h2>
        <p className="mk-privacy__subtitle">
          默认全部关闭：数据留在本机，不会用于模型训练。每次修改都会写入审计日志。
        </p>
      </header>

      <fieldset className="mk-privacy__group" disabled={saving}>
        <legend className="mk-privacy__legend">合规开关</legend>
        <ToggleRow
          checked={dataEgressEnabled}
          disabled={saving}
          onChange={(next) => void setToggle('dataEgress', next)}
          title="允许数据出境"
          description="关闭时，应用不进行任何跨境/出站数据同步，本地优先。打开后允许按配置向境外服务传输数据。"
          ariaLabel="允许数据出境"
          describedBy="mk-privacy-egress-desc"
        />
        <ToggleRow
          checked={modelTrainingEnabled}
          disabled={saving}
          onChange={(next) => void setToggle('modelTraining', next)}
          title="用于模型训练/改进"
          description="关闭时，你的内容不会被用于训练或改进模型。打开即表示同意按供应商条款提交数据用于训练。"
          ariaLabel="用于模型训练或改进"
          describedBy="mk-privacy-training-desc"
        />
      </fieldset>

      {saving ? (
        <p className="mk-privacy__status" role="status" aria-live="polite">
          正在保存隐私设置…
        </p>
      ) : null}
      {saveError ? (
        <p className="mk-privacy__error" role="alert">
          保存失败：{saveError}
          <button type="button" className="mk-privacy__dismiss" onClick={clearSaveError}>
            关闭
          </button>
        </p>
      ) : null}

      <section className="mk-privacy__audit-note" aria-label="审计说明">
        <p>
          开关的每次变更都会记录为 <code>config_update</code> 审计事件，可在「权限与安全」的
          任务审计链中追溯；默认安全值为全部关闭。
        </p>
      </section>
    </div>
  );
}
