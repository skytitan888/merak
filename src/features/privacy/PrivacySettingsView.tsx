// SPDX-License-Identifier: MIT

/**
 * 数据与隐私设置视图（M1S31，E2S4 五层骨架的 privacy 分区真实实现）。
 *
 * 两个合规开关默认全关（本地优先、默认不进训练），经 usePrivacySettings 写 AppConfig，
 * 后端在写成功后落 config_update 审计。开关用 ARIA switch（Toggle），状态不只靠颜色表达；
 * 打开任一开关都给出风险说明。五态：loading 骨架 / error 错误态 / ready 表单。
 * M1S6 起可见文案走 i18n，技术标识符（config_update）不翻译。
 */
import { ErrorState, SkeletonText, Toggle } from '../../components/ui';
import { useI18n } from '../../lib/i18n';
import { PrivacyBadge } from './PrivacyBadge';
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
  const { t } = useI18n();
  const {
    state,
    error,
    telemetryEnabled,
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
        <ErrorState title={t('privacy.loadError')} {...(error ? { diagnostic: error } : {})} />
      </div>
    );
  }

  return (
    <div className="mk-privacy">
      <header className="mk-privacy__header">
        <h2 className="mk-privacy__title">{t('privacy.title')}</h2>
        <p className="mk-privacy__subtitle">{t('privacy.subtitle')}</p>
      </header>

      <PrivacyBadge
        telemetryEnabled={telemetryEnabled}
        dataEgressEnabled={dataEgressEnabled}
        modelTrainingEnabled={modelTrainingEnabled}
      />

      <fieldset className="mk-privacy__group" disabled={saving}>
        <legend className="mk-privacy__legend">{t('privacy.groupLegend')}</legend>
        <ToggleRow
          checked={dataEgressEnabled}
          disabled={saving}
          onChange={(next) => void setToggle('dataEgress', next)}
          title={t('privacy.egress.title')}
          description={t('privacy.egress.desc')}
          ariaLabel={t('privacy.egress.title')}
          describedBy="mk-privacy-egress-desc"
        />
        <ToggleRow
          checked={modelTrainingEnabled}
          disabled={saving}
          onChange={(next) => void setToggle('modelTraining', next)}
          title={t('privacy.training.title')}
          description={t('privacy.training.desc')}
          ariaLabel={t('privacy.training.title')}
          describedBy="mk-privacy-training-desc"
        />
      </fieldset>

      {saving ? (
        <p className="mk-privacy__status" role="status" aria-live="polite">
          {t('privacy.saving')}
        </p>
      ) : null}
      {saveError ? (
        <p className="mk-privacy__error" role="alert">
          {t('privacy.saveError', { message: saveError })}
          <button type="button" className="mk-privacy__dismiss" onClick={clearSaveError}>
            {t('common.close')}
          </button>
        </p>
      ) : null}

      <section className="mk-privacy__audit-note" aria-label={t('privacy.auditNoteLabel')}>
        <p>{t('privacy.auditNote')}</p>
      </section>
    </div>
  );
}
