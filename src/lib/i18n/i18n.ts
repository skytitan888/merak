// SPDX-License-Identifier: MIT

/**
 * Pure i18n core (M1S6): no React, no IPC, no DOM — fully unit-testable.
 *
 * Design:
 * - `en` is the source of truth (its key union is `EnMessageKey`); every other
 *   dictionary is typed `Record<EnMessageKey, string>`, so a missing translation
 *   is a compile error rather than a runtime gap.
 * - A lookup that still misses (e.g. a stale bundle) falls back to English, then
 *   to the raw key, so the UI never renders `undefined` and never crashes.
 * - Interpolation uses `{name}` placeholders; unknown placeholders are left intact.
 */
import { en, type EnMessageKey } from './en';
import { zhCN } from './zh-CN';

/** Supported BCP-47 style locale wire values; mirrored by Rust `SUPPORTED_LANGUAGES`. */
export const SUPPORTED_LOCALES = ['en', 'zh-CN'] as const;
export type Locale = (typeof SUPPORTED_LOCALES)[number];

/** The fallback locale when a stored/requested value is not supported. */
export const DEFAULT_LOCALE: Locale = 'en';

export type MessageKey = EnMessageKey;
export type MessageDictionary = Record<MessageKey, string>;

const DICTIONARIES: Record<Locale, MessageDictionary> = {
  en,
  'zh-CN': zhCN,
};

/** Narrow an arbitrary locale string to a supported value, else the default. */
export function normalizeLocale(value: string | null | undefined): Locale {
  if (
    value !== null &&
    value !== undefined &&
    (SUPPORTED_LOCALES as readonly string[]).includes(value)
  ) {
    return value as Locale;
  }
  return DEFAULT_LOCALE;
}

/** Resolve the dictionary for a locale (unknown locale falls back to English). */
export function dictionaryFor(locale: Locale): MessageDictionary {
  return DICTIONARIES[locale] ?? en;
}

/**
 * Translate a key with optional `{placeholder}` interpolation.
 * Resolution order: active dictionary → English fallback → raw key.
 */
export function translate(
  locale: Locale,
  key: MessageKey,
  params?: Readonly<Record<string, string | number>>
): string {
  const dict = dictionaryFor(locale);
  const template = dict[key] ?? en[key] ?? key;
  if (!params) {
    return template;
  }
  return template.replace(/\{(\w+)\}/g, (match, name: string) =>
    Object.prototype.hasOwnProperty.call(params, name) ? String(params[name]) : match
  );
}

/**
 * Parity check used by tests: every non-English dictionary must define exactly the
 * same key set as the English source of truth (no missing, no extra keys).
 */
export function dictionariesHaveParity(): boolean {
  const englishKeys = Object.keys(en).sort();
  return SUPPORTED_LOCALES.every((locale) => {
    const keys = Object.keys(dictionaryFor(locale)).sort();
    return (
      keys.length === englishKeys.length && keys.every((key, index) => key === englishKeys[index])
    );
  });
}
