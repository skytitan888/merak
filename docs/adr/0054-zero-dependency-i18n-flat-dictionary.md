# ADR-0054: Zero-dependency i18n with a flat dictionary and a hardcode gate

- Status: Accepted
- Date: 2026-11-27
- Related: M1S6, F7 (settings center), ADR-0022 (accessibility baseline), ADR-0051 (bundle budget)

## Context

M1S6 requires an English-first UI with `zh-CN` retained, the language preference persisted in
the app config, and no hardcoded user-visible Chinese left in shipped components. The project
consistently avoids new runtime dependencies where a small in-tree implementation suffices
(ADR-0051's hand-rolled budget gate, ADR-0052's self-built tracing layer). Pulling in
`i18next`/`react-intl` would add runtime weight to an entry chunk already under a gzip budget,
plus a plugin/loader surface the app does not need for only two locales.

## Decisions

1. **No i18n library — a flat, dot-namespaced dictionary.** `src/lib/i18n/en.ts` is the single
   source of truth (`as const`); `zh-CN.ts` is typed `Record<EnMessageKey, string>`, so a missing
   translation is a compile error rather than a runtime gap. Keys are grouped by feature with
   dot prefixes (`sessions.*`, `timeline.*`, ...), not nested objects, keeping lookup trivial.
2. **Three-level resolution that never returns `undefined`.** `translate(locale, key, params)`
   looks in the active dictionary, falls back to English, then to the raw key. `{name}`-style
   interpolation replaces known params; unknown placeholders are left intact. This keeps the UI
   legible even if a key is temporarily missing.
3. **Locale is config-backed and switches without remounting the tree.** The Rust side extends
   the app config JSON schema from version 4 to 5 with a `language` field (default `"en"`,
   whitelist `en`/`zh-CN`); a narrow `set_language` IPC command persists it and writes a
   `config_update` audit entry. Note this is the **AppConfig JSON schema**, independent of the
   SQLite `user_version` (which remains 8). `I18nProvider` reads the config on mount and only
   swaps the dictionary reference on change, so draft text, scroll position, and expanded panels
   survive a language switch (the acceptance criterion) because no component subtree remounts.
4. **Hooks rules are honored at the boundary.** The provider resolves the initial locale inside
   an effect and applies it via a `void Promise.resolve().then(...)` microtask rather than a
   synchronous `setState` in the effect body, satisfying the strict `react-hooks` set-state-in-
   effect rule. Pure modules (e.g. `timeline/types.ts`) cannot call the hook, so label maps store
   `MessageKey` values and components translate at render.
5. **Technical identifiers are never translated.** Provider ids, MCP server/tool names, error
   and audit action codes, the brand name `Merak`, and runtime data (message content, node
   titles) stay as-is. Only static UI copy moves into dictionaries; code comments and `console`
   output are not user-visible and remain untouched.
6. **A hardcode gate prevents regression.** `scripts/check-i18n-hardcode.mjs` (zero dependencies)
   scans `src/features`, `src/components`, and `src/app`, strips comments while preserving
   string/template/JSX text, and fails on any CJK literal outside the dictionaries. Tests,
   `.d.ts`, the `i18n/` directory, and the dev-only `StyleGuide.tsx` are excluded; an inline
   `i18n-ignore` marker covers deliberate exceptions. It runs in CI after the web lint gate.

## Consequences

- Components using `useI18n` must be rendered inside `I18nProvider`; their tests wrap renders
  accordingly and assert against the English default. This is mechanical and caught by the
  provider's explicit "must be used within an I18nProvider" error.
- Adding copy means editing two files (`en.ts` + `zh-CN.ts`) in lockstep; the `Record` type and
  the existing parity test enforce this.
- Out of scope for M1: pluralization rules, date/number/currency formatting, RTL, and locales
  beyond `en`/`zh-CN`. The flat-dictionary shape and interpolation leave room to add these
  without changing component call sites.
- The gate is line-based and deliberately simple; a deliberately retained string needs the
  explicit `i18n-ignore` marker rather than being silently skipped.
