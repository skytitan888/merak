// SPDX-License-Identifier: MIT

// Single import surface for the i18n layer (M1S6). Components import { useI18n } from here.
export { en, type EnMessageKey } from './en';
export { zhCN } from './zh-CN';
export {
  DEFAULT_LOCALE,
  SUPPORTED_LOCALES,
  dictionaryFor,
  dictionariesHaveParity,
  normalizeLocale,
  translate,
  type Locale,
  type MessageDictionary,
  type MessageKey,
} from './i18n';
export { I18nProvider, useI18n, type I18nContextValue } from './I18nProvider';
