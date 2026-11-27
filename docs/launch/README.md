# Merak Overseas Cold-Start Launch Kit

Story **M1S30**. English-language launch materials for the first public,
overseas cold start of **Merak** — a local-first, lightweight desktop workbench
for AI agents, built with Tauri 2, Rust, and React 19. Windows first, target
installer at or below 30 MB.

This kit is the single index for every public-facing artifact produced for the
launch. All copy is English. Technical identifiers, ADR numbers, and feature
codes (for example `F3`, `F8`, `F16`) are kept verbatim and must not be
reworded in translation or editing.

## Status and honesty rules

Merak is tracking the **M1 trusted MVP** milestone. The following are **not
shipped** and must always be presented as roadmap, never as features:

- Code-signed release binaries (blocked on signing secrets and repository plan).
- The VLM screenshot-fallback channel for computer-use (planned after the UIA executor).
- Full cross-app computer-use on locked-down, real third-party machines (only controlled, in-process and clean-machine demos exist today).
- macOS and Linux packaging for computer-use (the desktop shell targets three platforms; computer-use is Windows first by ADR-0003).
- External-provider end-to-end runs in CI (require CI secrets).

Do not claim "fully autonomous" computer-use. The product promise is controlled
scenarios plus human approval and rollback. Benchmarks are targets unless a
measured result is cited: installer at or below 30 MB (target), cold start at or
below 2 s (target), 100+ session search under 1 s (verified by an automated
120-session test, see ADR-0043).

## Kit contents

| File                                               | Purpose                                                                                                                                                       | Audience                                   |
| -------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------ |
| [technical-blog.md](./technical-blog.md)           | Full-length technical blog post on local-first architecture, hard-gate approval, typed timeline, fail-safe UIA computer-use, and zero-dependency engineering. | Rust / Tauri / MCP engineers               |
| [product-hunt.md](./product-hunt.md)               | Product Hunt launch pack: tagline, description, maker comment, feature bullets, topics, launch-day checklist, asset dimensions.                               | Product Hunt visitors and makers           |
| [hacker-news.md](./hacker-news.md)                 | Show HN post with title options, body, and drafted honest replies to likely tough comments.                                                                   | Hacker News technical readers              |
| [reddit.md](./reddit.md)                           | Separately framed posts and comment replies for r/rust and r/LocalLLaMA.                                                                                      | Rust developers; local-inference community |
| [screenshot-shotlist.md](./screenshot-shotlist.md) | Ordered visual shot list with filenames, aspect ratios, and the privacy/trust narrative each image supports.                                                  | Whoever produces the screenshots and GIFs  |

Grounding sources live outside this folder and must be re-read before any
factual edit: the root `README.md`, `research/merak-commercial-project-brief.md`,
`research/merak-m1-breakdown.md`, and the ADRs under `docs/adr/` (notably
ADR-0029 through ADR-0032, ADR-0045, and ADR-0054).

## One-click publish runbook (manual posting)

There is deliberately **no automated posting**. Every external action below is
a manual step executed by a human. This runbook is the checklist that makes the
launch repeatable and safe; nothing here calls a social API, schedules a post,
or creates a public release on its own.

### Phase 0 — Preflight (all must pass before any public step)

1. **Repository public-ready.**
   - Confirm the private repository `skytitan888/merak` is ready to flip public, or that the chosen public mirror is prepared.
   - Search the full tree for secrets, internal hostnames, personal paths, and tokens; confirm the keyring/local-vault design means no keys are committed.
   - Confirm no internal-only issue, screenshot, or research note is exposed.
2. **License files present.**
   - `LICENSE` (MIT for the core) is present at the repository root.
   - `LICENSE-FSL.md` (FSL-1.1-MIT for enterprise/advanced modules) is present and the dual-license boundary matches ADR-0002 and ADR-0046.
   - SPDX license headers and the license CI gate are green.
3. **Screenshots regenerated.**
   - Capture every entry in [screenshot-shotlist.md](./screenshot-shotlist.md) against a clean build with fake/demo data only.
   - Re-check each image for real API keys, real usernames, personal file paths, and real conversation content; replace with demo fixtures.
   - Confirm the F16 privacy badges are visible in the settings shot.
4. **Version tag and release notes.**
   - Confirm the semantic version tag intended for launch exists and matches the in-app version.
   - Confirm release notes state the M1 scope and the roadmap items above without overclaiming.
   - Mark binaries clearly if they are unsigned; do not present unsigned builds as signed.
5. **Copy review.**
   - All five content files use English and keep ADR numbers and feature codes intact.
   - Every benchmark is labeled target or measured; no number outside the stated targets appears.
   - All `[Screenshot: ...]` and `[GIF: ...]` placeholders are either replaced with real assets or the surrounding copy is adjusted so no broken image is referenced.
6. **Links and feedback channels.**
   - The GitHub URL, issue tracker, and chosen feedback channels resolve and are monitored.
   - Every cross-link inside `docs/launch/` works.

### Phase 1 — Repository and long-form (manual)

1. Publish or open the repository manually; verify the README renders and licenses display.
2. Create the GitHub release manually against the version tag; attach the Windows installer and checksums; state signing status honestly.
3. Publish the technical blog manually on the chosen platform (for example the project blog and a dev-community mirror). Use [technical-blog.md](./technical-blog.md) as the source of truth and insert the real screenshots.

### Phase 2 — Launch day (manual, in this order)

1. Product Hunt: follow [product-hunt.md](./product-hunt.md) launch-day checklist; upload all assets at the specified dimensions; the maker posts the first comment manually.
2. Hacker News: submit one Show HN post manually using [hacker-news.md](./hacker-news.md); choose one title; do not repost if the first submission does not gain traction.
3. Reddit: post manually and separately in r/rust and r/LocalLLaMA using [reddit.md](./reddit.md); respect each subreddit's self-promotion rules and engage as a person, not a press account.
4. Monitor the feedback channels defined in Phase 0; route bugs to GitHub issues and record recurring questions for the launch retrospective.

### Phase 3 — Post-launch (manual)

1. Triage every comment and issue; answer the tough technical questions using the drafted replies rather than improvising claims.
2. Correct any public copy that overstates M1 scope; never edit a claim to sound further along than the code.
3. Capture metrics (stars, downloads, feedback themes) manually for the retrospective; the north-star metric is weekly active agent sessions (WAAS).

## Maintenance

When a roadmap item ships, update both the "Status and honesty rules" section
here and every file that mentions the item, in the same change. If the
underlying ADR changes, update the blog citation rather than leaving a stale
ADR number in public copy.
