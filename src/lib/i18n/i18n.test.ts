// SPDX-License-Identifier: MIT

import { describe, expect, it } from 'vitest';

import { en } from './en';
import { zhCN } from './zh-CN';
import {
  DEFAULT_LOCALE,
  SUPPORTED_LOCALES,
  dictionariesHaveParity,
  normalizeLocale,
  translate,
} from './i18n';

describe('i18n pure core', () => {
  it('ships English as the default and supports en + zh-CN', () => {
    expect(DEFAULT_LOCALE).toBe('en');
    expect([...SUPPORTED_LOCALES]).toEqual(['en', 'zh-CN']);
  });

  it('keeps every dictionary at exact key parity with the English source', () => {
    expect(dictionariesHaveParity()).toBe(true);
    expect(Object.keys(zhCN).sort()).toEqual(Object.keys(en).sort());
  });

  it('translates a known key in each locale', () => {
    expect(translate('en', 'nav.chat')).toBe('Chat');
    expect(translate('zh-CN', 'nav.chat')).toBe('对话');
  });

  it('interpolates {placeholders} and leaves unknown ones intact', () => {
    expect(translate('en', 'messages.count', { count: 3 })).toBe('3 messages');
    expect(translate('zh-CN', 'messages.count', { count: 3 })).toBe('3 条消息');
    // Unknown placeholder is preserved verbatim; known ones still resolve.
    expect(translate('en', 'messages.count', { count: 1, extra: 'x' })).toBe('1 messages');
    expect(translate('en', 'nav.chat', { count: 1 })).toBe('Chat');
  });

  it('normalizes unknown / blank / nullish locales to the English default', () => {
    expect(normalizeLocale('fr-FR')).toBe('en');
    expect(normalizeLocale('zh')).toBe('en');
    expect(normalizeLocale('')).toBe('en');
    expect(normalizeLocale(null)).toBe('en');
    expect(normalizeLocale(undefined)).toBe('en');
  });

  it('never returns undefined for a valid key even if a dictionary were stale', () => {
    for (const key of Object.keys(en) as (keyof typeof en)[]) {
      expect(translate('en', key)).toBeTypeOf('string');
      expect(translate('zh-CN', key).length).toBeGreaterThan(0);
    }
  });
});
