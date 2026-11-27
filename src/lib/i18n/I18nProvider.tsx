// SPDX-License-Identifier: MIT

/**
 * React binding for the i18n core (M1S6).
 *
 * - `I18nProvider` reads the persisted locale from `ipc.getConfig` once on mount
 *   (microtask-deferred setState per the react-hooks rule: no synchronous setState
 *   in an effect body), and holds the active locale in state. Switching locale only
 *   swaps the dictionary reference — the component tree is never remounted, so open
 *   work (drafts, scroll, expanded rows) survives a language switch.
 * - `useI18n` exposes `t(key, params)` plus the locale and a `changeLocale` writer
 *   backed by the narrow `setLanguage` IPC command. Outside Tauri (jsdom/preview)
 *   the provider degrades to the default locale without calling IPC.
 */
import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
} from 'react';
import type { ReactNode } from 'react';

import { ipc, isTauriRuntime } from '../ipc';
import { DEFAULT_LOCALE, normalizeLocale, translate, type Locale, type MessageKey } from './i18n';

export interface I18nContextValue {
  locale: Locale;
  t: (key: MessageKey, params?: Record<string, string | number>) => string;
  /** Persist + apply a locale; returns false (keeping the old locale) on failure. */
  changeLocale: (next: Locale) => Promise<boolean>;
  changing: boolean;
}

const I18nContext = createContext<I18nContextValue | null>(null);

export function I18nProvider({ children }: { children: ReactNode }): React.JSX.Element {
  const [locale, setLocale] = useState<Locale>(DEFAULT_LOCALE);
  const [changing, setChanging] = useState(false);
  const actionSeq = useRef(0);

  useEffect(() => {
    let cancelled = false;
    if (!isTauriRuntime()) {
      // jsdom / plain browser preview: stay on the default locale, no IPC.
      return () => {
        cancelled = true;
      };
    }
    async function load(): Promise<void> {
      try {
        const config = await ipc.getConfig();
        if (cancelled) return;
        const next = normalizeLocale(config.language);
        // Defer the state write out of the effect body (react-hooks set-state-in-effect).
        void Promise.resolve().then(() => {
          if (!cancelled) setLocale(next);
        });
      } catch {
        // Config unavailable: keep the default English locale rather than blocking render.
      }
    }
    void load();
    return () => {
      cancelled = true;
    };
  }, []);

  const changeLocale = useCallback(async (next: Locale): Promise<boolean> => {
    const seq = ++actionSeq.current;
    setChanging(true);
    try {
      if (isTauriRuntime()) {
        const updated = await ipc.setLanguage({ language: next });
        if (actionSeq.current !== seq) return false;
        setLocale(normalizeLocale(updated.language));
      } else {
        setLocale(next);
      }
      return true;
    } catch {
      return false;
    } finally {
      if (actionSeq.current === seq) setChanging(false);
    }
  }, []);

  const value = useMemo<I18nContextValue>(
    () => ({
      locale,
      changing,
      changeLocale,
      t: (key, params) => translate(locale, key, params),
    }),
    [locale, changing, changeLocale]
  );

  return <I18nContext.Provider value={value}>{children}</I18nContext.Provider>;
}

export function useI18n(): I18nContextValue {
  const ctx = useContext(I18nContext);
  if (!ctx) {
    throw new Error('useI18n must be used within an I18nProvider');
  }
  return ctx;
}
