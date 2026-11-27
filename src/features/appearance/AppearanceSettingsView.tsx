// SPDX-License-Identifier: MIT

/**
 * 外观设置视图（M1S6，E2S4 五层骨架的 appearance 分区真实实现）。
 *
 * M1 仅落地界面语言：经 I18nProvider 的 changeLocale 写入 AppConfig.language（schema 5），
 * 后端落 config_update 审计；切换只换字典引用、不重挂组件树，进行中的工作不丢。
 * 主题/密度等外观偏好留后续里程碑。
 */
import { Select } from '../../components/ui';
import { useI18n, SUPPORTED_LOCALES, type Locale, type MessageKey } from '../../lib/i18n';
import './appearance.css';

const LOCALE_LABEL_KEYS: Record<Locale, MessageKey> = {
  en: 'appearance.language.en',
  'zh-CN': 'appearance.language.zh-CN',
};

export function AppearanceSettingsView(): React.JSX.Element {
  const { locale, t, changeLocale, changing } = useI18n();

  const options = [...SUPPORTED_LOCALES].map((value) => ({
    value,
    label: t(LOCALE_LABEL_KEYS[value]),
  }));

  return (
    <div className="mk-appearance">
      <header className="mk-appearance__header">
        <h2 className="mk-appearance__title">{t('appearance.title')}</h2>
        <p className="mk-appearance__subtitle">{t('appearance.languageHelp')}</p>
      </header>

      <fieldset className="mk-appearance__group" disabled={changing}>
        <legend className="mk-appearance__legend">{t('appearance.languageLabel')}</legend>
        <div className="mk-appearance__row">
          <Select
            className="mk-appearance__language"
            label={t('appearance.languageLabel')}
            value={locale}
            options={options}
            disabled={changing}
            aria-busy={changing}
            onChange={(event) => {
              const next = event.currentTarget.value as Locale;
              void changeLocale(next);
            }}
          />
          {changing ? (
            <p className="mk-appearance__status" role="status" aria-live="polite">
              {t('appearance.languageSaving')}
            </p>
          ) : null}
        </div>
      </fieldset>
    </div>
  );
}
