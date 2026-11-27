# ADR-0055: Privacy badges (F16) and a manual-only overseas launch kit

- Status: Accepted
- Date: 2026-11-27
- Related: M1S30, F16 (privacy badges and data-flow visibility), ADR-0016 (telemetry off by default), ADR-0047 (privacy toggles and compliance base), ADR-0054 (i18n)

## Context

M1S30 closes two distinct work items: the F16 privacy badges (brief §F16: offline / zero-telemetry /
local-memory promises made visible) and the overseas cold-start launch kit (technical blog plus
Product Hunt / Hacker News / Reddit copy and a screenshot shotlist). The trust positioning of the
product rests on claims that must never overstate reality, and every launch action has to stay a
human decision — the app must never post anything on the user's behalf. The launch kit also has to
be English-first, which M1S6 (ADR-0054) just made possible.

## Decisions

1. **Badges are a pure presentational component driven by real config, never a hardcoded promise.**
   `PrivacyBadge` takes `telemetryEnabled` / `dataEgressEnabled` / `modelTrainingEnabled` booleans
   sourced from `AppConfig` (read through `usePrivacySettings`) and renders only what the config
   says. There is no static "we are private" label; each badge reflects a live signal, so a future
   feature that flips a default cannot leave a misleading badge behind. All three signals default
   to off (ADR-0016, ADR-0047).
2. **Safe defaults render `success`; any enabled signal degrades that badge to `warning`.** When all
   three are off the cluster is uniformly `success` tone; turning any one on changes only the
   affected badge to `warning`, honestly describing the active state rather than masquerading as
   fully private. Tone never carries the meaning alone — every badge also has a text label
   (WCAG 1.4.1), and all labels go through the i18n dictionary (`privacy.badge.*`), not hardcoded
   strings.
3. **The cluster uses `role="group"`, not an implicit region landmark.** A `<section aria-label>`
   exposes an implicit `region` landmark and would add a navigation landmark on every settings
   view; the badge cluster is descriptive grouping, not a destination. It is therefore a plain
   `<div role="group" aria-label="…">`, which screen readers still announce as a labelled group
   without polluting the landmark list.
4. **The launch kit lives in `docs/launch/` as plain Markdown and is fully manual.** Six files
   (index/runbook, technical blog, Product Hunt, Hacker News, Reddit, screenshot shotlist) contain
   copy and checklists only; there is no automation, no API token, and no posting code. A runbook
   makes explicit that preflight counters, subreddit rules, and asset dimensions must be
   re-verified by a human before publishing. Benchmarks (≤30 MB, ≤2 s) are labelled targets except
   where an automated test already backs the claim (FTS5 search, ADR-0043); roadmap items
   (unsigned releases, VLM fallback, broad cross-app computer-use, external-provider CI) are never
   described as shipped.
5. **README badges are static shields, not app telemetry.** The root README adds a "Privacy posture"
   section with three `shields.io` static badges and prose pointing at the in-app
   Settings → Data & privacy view and `docs/launch/`. These are documentation-only images, are not
   bundled into the app, and add no runtime dependency or network call for end users. No new
   production dependency is introduced by this Story.

## Consequences

- The privacy view now surfaces the three F16 commitments at a glance, and the badge text is fully
  bilingual via the M1S6 dictionaries; the hardcode gate keeps the new strings out of the component
  source.
- Title-bar badge integration (brief §F16 mentions a title-bar surface) is deferred; the badge
  cluster currently lives in the privacy settings view only.
- The launch kit contains explicit placeholders for the public repository URL and feedback
  channels rather than fabricated links, and screenshot/GIF assets still have to be produced by a
  human following `screenshot-shotlist.md`.
- The component assumes its three inputs; a future config field needs an explicit badge entry here,
  keeping "no silent claim" enforceable in review.
- Verification: 28 vitest files / 124 tests pass (3 new `PrivacyBadge` tests covering all-off,
  all-on, and mixed states), `pnpm lint:web` and the i18n hardcode gate are clean, and the launch
  Markdown is Prettier-formatted with no emoji or CJK content.
