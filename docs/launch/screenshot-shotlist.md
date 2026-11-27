# Merak Launch Visuals — Ordered Shot List

This is the production brief for every launch image and GIF. No images are
stored in this folder; each entry specifies what to capture, the filename to
save, the aspect ratio, and the privacy or trust narrative the asset supports.

## Capture rules (apply to every entry)

- Use a clean build of the launch version on a clean Windows user profile with demo data only.
- Never show real API keys, real account names, personal file paths, real email addresses, or real conversation content. Use a demo persona and generated fixtures.
- Keep the English UI for all overseas launch assets; technical identifiers and ADR/error codes stay untranslated.
- Capture at high DPI and export at the exact pixel dimensions in [product-hunt.md](./product-hunt.md); the ratios below define the framing.
- Do not add a verified-publisher badge or any visual implying a signed release while M1 installers remain unsigned.
- Computer-use footage may show only the controlled Notepad/browser scenario; never edit footage to imply full autonomy.
- If a feature listed here is not shippable by capture day, keep the placeholder entry in the kit and cut the asset rather than faking the screen.

## Ordered shot list

### S01 — App icon and wordmark

- **Target screen/feature:** Product mark used for the Product Hunt icon, social avatar, and favicon.
- **What to show:** The Merak icon on a neutral background with enough safe-zone padding for circular crops; optionally a second lockup with the wordmark.
- **Suggested filename:** `merak-icon-200.png`, `merak-wordmark-lockup.png`
- **Aspect ratio:** 1:1 for the icon; 3:2 for the wordmark lockup.
- **Privacy/trust narrative:** Establishes a calm, professional identity before any feature claim; signals a serious tool rather than a chat toy.

### S02 — Three-pane workbench hero

- **Target screen/feature:** Main application shell — session list, chat pane, and step timeline together.
- **What to show:** A multi-turn demo session with a provider switcher visible, streamed assistant output, and the three-pane responsive layout at default window size.
- **Suggested filename:** `01-workbench-hero.png`
- **Aspect ratio:** 16:10 (gallery hero, 1270 x 790 px).
- **Privacy/trust narrative:** First impression of "watch every step": the timeline is visible beside the conversation instead of hiding agent behavior behind a spinner.

### S03 — Multi-provider settings with local option

- **Target screen/feature:** Provider configuration screen covering OpenAI, Anthropic, OpenAI-compatible endpoints, and local Ollama.
- **What to show:** The provider list with Ollama selected and a localhost endpoint; any key field rendered empty or masked, never populated.
- **Suggested filename:** `02-providers-byoK-ollama.png`
- **Aspect ratio:** 16:10.
- **Privacy/trust narrative:** BYOK and local inference choice; visually reinforces that keys stay with the user and a fully local model path exists.

### S04 — Hard approval dialog (payment class)

- **Target screen/feature:** Non-dismissible approval dialog for a hard-gated sensitive action (ADR-0029, ADR-0031).
- **What to show:** The modal over a dimmed workbench with the sensitive action labeled (use a `payment` example), Allow/Ask/Deny controls, the disabled "always allow" treatment where applicable, and visible focus on the decision control. Include a callout-safe area noting Escape and backdrop dismissal are disabled.
- **Suggested filename:** `03-hard-gate-approval.png`
- **Aspect ratio:** 16:10.
- **Privacy/trust narrative:** The flagship trust claim made visible: a human verdict is mandatory and convenience cannot bypass it.

### S05 — Approval center and FIFO queue

- **Target screen/feature:** Root-mounted approval center showing queued requests one at a time.
- **What to show:** Two or more pending requests in the queue with the active one surfaced first, each with action, target, and session context using demo data.
- **Suggested filename:** `04-approval-center-queue.png`
- **Aspect ratio:** 16:10.
- **Privacy/trust narrative:** Demonstrates orderly human-in-the-loop control under concurrency, not a pop-up storm.

### S06 — Typed step timeline with node detail

- **Target screen/feature:** Persisted timeline of typed nodes (Plan, Tool, Observation, Artifact) with status and duration.
- **What to show:** A task with at least five nodes, mixed Running/Done/Error states, a selected Tool node revealing stable error-code detail rather than a raw English exception.
- **Suggested filename:** `05-typed-timeline-detail.png`
- **Aspect ratio:** 16:10.
- **Privacy/trust narrative:** Replayable, structured evidence of what the agent did — the visibility half of the trust model.

### S07 — Replay after restart

- **Target screen/feature:** Same session restored after an application restart, timeline repopulated from SQLite.
- **What to show:** The replayed timeline matching the live view, with a subtle annotation that persistence and replay share one rendering pipeline.
- **Suggested filename:** `06-timeline-replay.png`
- **Aspect ratio:** 16:10.
- **Privacy/trust narrative:** Auditability survives restarts; history is local data the user keeps, not a server session.

### S08 — Checkpoint list and diff

- **Target screen/feature:** Git worktree checkpoint list with diff and rollback controls (ADR-0037).
- **What to show:** Multiple labeled checkpoints under a demo session, a file diff view, and the rollback action; include the byte-identical verification wording in a callout.
- **Suggested filename:** `07-checkpoint-diff.png`
- **Aspect ratio:** 16:10.
- **Privacy/trust narrative:** Agents can change files, but every change is reversible with verified, not assumed, restoration.

### S09 — Directory snapshot rollback

- **Target screen/feature:** Non-git directory snapshot panel (ADR-0038).
- **What to show:** A snapshot summary with source directory, file count, and rollback result on demo folders; avoid real personal paths.
- **Suggested filename:** `08-directory-snapshot.png`
- **Aspect ratio:** 16:10.
- **Privacy/trust narrative:** Safety is not limited to repositories; ordinary directories get the same fail-closed rollback guarantee.

### S10 — Audit chain and JSONL export

- **Target screen/feature:** Security settings view with the ordered per-task audit chain and JSONL export control (ADR-0039).
- **What to show:** An ordered list including an approval, a denial, and a result with checkpoint linkage; an export path field containing a demo path.
- **Suggested filename:** `09-audit-chain-jsonl.png`
- **Aspect ratio:** 16:10.
- **Privacy/trust narrative:** Users own a portable, causal record they can hand to a reviewer without granting access to the app.

### S11 — Privacy settings and F16 privacy badges

- **Target screen/feature:** Settings privacy area with telemetry default-off, data-egress and model-training toggles, and the F16 privacy badge visuals.
- **What to show:** Explicit "off" states with badge treatments such as local storage, no forced telemetry, keyring-held keys, and fail-closed containment; include a data-flow style indicator if the F16 surface renders one. Badges must reflect actual implemented behavior, not roadmap items.
- **Suggested filename:** `10-privacy-badges-settings.png`
- **Aspect ratio:** 16:10.
- **Privacy/trust narrative:** The densest trust asset: privacy as visible, audited defaults rather than a paragraph in a policy document.

### S12 — Local MCP grants and denial audit

- **Target screen/feature:** In-process local MCP server grant table and a denied, audited overreach attempt (ADR-0041, ADR-0042).
- **What to show:** The default-empty grant table, one narrowly scoped read-only grant, and an audit entry for a denied path with the stable `mcp.local.not_granted` code; use a synthetic path that clearly demonstrates the containment boundary.
- **Suggested filename:** `11-local-mcp-containment.png`
- **Aspect ratio:** 16:10.
- **Privacy/trust narrative:** Least privilege by default; symlink and junction escapes fail closed and denials are recorded, not silently swallowed.

### S13 — Session search and archive

- **Target screen/feature:** FTS5 trigram session search plus soft archive controls (ADR-0043, ADR-0044).
- **What to show:** A library of 100+ seeded demo sessions, an instant filtered result, and the archived/active scope switch.
- **Suggested filename:** `12-session-search-archive.png`
- **Aspect ratio:** 16:10.
- **Privacy/trust narrative:** Local-first can still feel fast; search runs on-device with no external indexing service.

### S14 — Controlled computer-use demo (still frame)

- **Target screen/feature:** Windows UIA computer-use against the controlled Notepad or browser demo scenario (ADR-0045).
- **What to show:** Merak in the background with a target application receiving a background action, plus the timeline/observer entry for the action; annotate "controlled demo" and "no focus theft".
- **Suggested filename:** `13-computer-use-controlled.png`
- **Aspect ratio:** 16:10.
- **Privacy/trust narrative:** Automation that does not hijack the cursor or foreground window, stops on first failure, and reads values back to verify them.

### S15 — GIF: hard-gate approval flow

- **Target screen/feature:** End-to-end approval request through dialog decision to audit entry.
- **What to show:** Agent initiates a sensitive call, the non-dismissible dialog appears, the user chooses Deny, the backend is never called, and the denial appears in the audit chain. Keep under 15 seconds and 5 MB.
- **Suggested filename:** `gif-01-hard-gate-flow.gif`
- **Aspect ratio:** 16:10.
- **Privacy/trust narrative:** Motion proof of the flagship claim: deny actually stops the action and leaves evidence.

### S16 — GIF: checkpoint rollback

- **Target screen/feature:** A file modification followed by checkpoint rollback.
- **What to show:** A demo file is changed by an agent step, the user selects a checkpoint, rollback runs, and byte-identical verification is shown. Keep under 15 seconds and 5 MB.
- **Suggested filename:** `gif-02-checkpoint-rollback.gif`
- **Aspect ratio:** 16:10.
- **Privacy/trust narrative:** Reversibility is a product feature, not a git homework exercise.

### S17 — GIF: background computer-use without focus theft

- **Target screen/feature:** Controlled UIA action while the user works in another foreground window.
- **What to show:** The user's active window retains focus while the target app updates in the background, followed by the readback-verified success node. Keep under 20 seconds and 5 MB; label as a controlled demo.
- **Suggested filename:** `gif-03-background-uia.gif`
- **Aspect ratio:** 16:10.
- **Privacy/trust narrative:** Computer-use that coexists with the human instead of taking over the machine.

### S18 — Social share preview

- **Target screen/feature:** Link-unfurl image for Product Hunt, blog, and social shares.
- **What to show:** A short headline ("Local-first AI agent workbench with hard approval gates"), the workbench hero, and platform-safe margins for overlay UI.
- **Suggested filename:** `social-share-1200x630.png`
- **Aspect ratio:** 1.91:1 (1200 x 630 px).
- **Privacy/trust narrative:** Carries the single differentiated idea in a thumbnail: control and local ownership.

## Privacy badge visual spec (F16)

The badge set is part of S11 and may also be reused in the blog and social
assets. Produce four badges with identical geometry, dual color-plus-text
encoding for accessibility (WCAG 1.4.1), and copy tied only to implemented M1
behavior:

| Badge id | Label text              | Visual treatment                                | Backed by                                                                                  |
| -------- | ----------------------- | ----------------------------------------------- | ------------------------------------------------------------------------------------------ |
| B01      | Local storage           | Database/device glyph, neutral-positive color   | SQLite on-device storage for sessions, timeline, checkpoints, audit.                       |
| B02      | No forced telemetry     | Shield with off-state glyph, explicit off color | Telemetry defaults off; no reporting consumer exists in M1 (ADR-0016).                     |
| B03      | Keys in system vault    | Keyring glyph                                   | Secret storage via system keyring/local vault; logs redact keys and bearer tokens.         |
| B04      | Fail-closed containment | Boundary/gate glyph, warning-safe color         | Default-empty local MCP grants plus lexical and physical path checks (ADR-0041, ADR-0042). |

Do not create badges for roadmap capabilities such as signed releases, the VLM
fallback, SOC 2, or ISO 27001. If a badge is requested for a roadmap item,
record the request and defer the asset until the capability ships.

## Placeholder convention

While assets are missing, reference them in launch copy with the exact
`[Screenshot: ...]` or `[GIF: ...]` placeholder wording used in the other kit
files. Remove each placeholder only when the real, privacy-reviewed asset is
saved under the matching filename.
