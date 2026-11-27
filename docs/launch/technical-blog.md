# Merak: A Local-First AI Agent Workbench in Rust Where "Approve" Cannot Be Bypassed

_A technical walkthrough of the Tauri 2 + Rust + React 19 architecture behind Merak: the hard-gate approval kernel, its oneshot IPC event chain, the typed step timeline, fail-safe Windows computer-use, and the cost of skipping convenience dependencies._

## The problem we kept coming back to

AI agent clients converge on two failure modes: browser apps that hand your data to someone else's runtime, or heavyweight Electron desktops that request broad permissions and execute tool calls behind a spinner. When an agent can spend money, send a message, delete files, or push a commit, "the model probably won't do that" is not a safety mechanism.

Merak is our answer: a local-first desktop workbench that aggregates multiple LLM providers and MCP tools behind one GUI, makes every step inspectable, and stops four categories of sensitive action behind a hard, non-bypassable human gate. The installer target is at or below 30 MB, cold start is targeted at or below 2 s, and data stays on device by default. This is an M1 trusted MVP, so unfinished work is labeled as such.

[Screenshot: Merak three-pane workbench showing a chat session, the typed step timeline, and the provider switcher]

## Why local-first, and what it constrains

Local-first is a constraint, not a slogan. Sessions, messages, timeline nodes, checkpoints, and audit events live in local SQLite through `rusqlite` with explicit schema migrations; there is no cloud VM or server-side session store. Telemetry defaults to off under a test pinning that default, with no upload code path today (ADR-0016). API keys belong in the system keyring or a local vault, never in the repository or a log line.

Running on the user's machine shapes the security model. The in-process local MCP server can touch the filesystem, so containment has to be real: a default-empty grant table means deny-all, and every path passes both lexical normalization and physical canonicalization so symlinks and junctions cannot escape the granted scope. Any canonicalization failure fails closed (ADR-0041, ADR-0042).

## Architecture: thin Tauri shell, Rust core, typed React UI

The stack was chosen under hard size and credential-safety constraints (ADR-0001). A Tauri 2 shell renders through the system WebView — WebView2, WKWebView, or WebKitGTK — so there is no bundled Chromium. Rust splits into a library crate and thin binary, with modular packages for sessions, storage and migrations, policy, timeline, checkpoints and snapshots, audit, logging, computer-use, and a separate MCP runtime.

The frontend is React 19 with strict TypeScript and Vite, shipping no UI framework dependency; hand-rolled tokens and components keep the bundle from silently growing. IPC uses Tauri commands and events with `specta`-generated TypeScript types, so Rust DTOs and the frontend contract cannot drift without a build failure.

## The approval kernel: four hard gates and a oneshot decision

The central rule is simple to state and expensive to implement: **payment**, **send_message**, **delete**, and **commit** always require a human decision, in every mode, even for a tool previously marked trusted.

The classifier is a pure function, `classify_sensitive_action(tool_name) -> Option<SensitiveAction>`, with a fixed priority order (payment, delete, commit, send_message) chosen by blast radius, so it is deterministic and unit-testable. The keyword heuristic is an explicit M1 placeholder; the end state is tool annotations and metadata, with the classifier kept as a fallback (ADR-0029). One enum, `PolicyDecision { Allow, Ask, Deny }`, serves both layers: the policy engine answers "should we ask", and an `ApprovalPrompter` trait answers "what did the human say".

When a tool call reaches the MCP runtime, the gate runs before the backend is invoked. A Deny writes an audit record and returns the stable code `mcp.runtime.approval_denied`, with tests asserting the backend call count stays at zero.

The UI hand-off is a oneshot channel event chain (ADR-0030). A registry maps each unique `approval-{seq}` id to a `oneshot::Sender<PolicyDecision>`. Registration happens first, then the `ApprovalRequest` event is published, and only then does Rust await the receiver — ordering that prevents an "unknown request" race when the frontend answers instantly. If the receiver is dropped because the window closes or the UI crashes, the verdict converges to Deny, never to a silent allow. The dialog cannot be dismissed: Escape, backdrop clicks, and the close control are disabled, focus is trapped, and requests are served one at a time FIFO with `role="alert"` and color-plus-text encoding for accessibility (ADR-0031).

Trusted-tool grants live in a versioned JSON config rather than SQLite, and every adjudication re-reads the file; a read failure fails closed to strict mode with no grants (ADR-0032). The two-tier rule is the trust story in one sentence: a grant may auto-allow ordinary tools, but a hard-gated action never consumes a grant and always reaches a human.

## A typed, replayable step timeline

"Watch every step" needs a data model, not a log dump. The Rust emitter produces typed nodes with a fixed vocabulary — `Plan`, `Tool`, `Observation`, `Artifact` — and a `Running`, `Done`, `Error` status, serialized with snake-case wire values matching the TypeScript literals exactly (ADR-0033). Each tool call emits paired start and finish events against the same node id; the UI upserts by id, so a terminal state never becomes a duplicate row. On the M1 MCP path, tool nodes are the live producers, while the enum and persistence contract already cover the other kinds.

Nodes persist to a `timeline_nodes` table that stores the full JSON document as the source of truth, letting the shape evolve without table migrations (ADR-0034). Replay after restart reads the same JSON through the same parser and upsert path as the live stream — one rendering pipeline, not separate "live" and "history" implementations. A persistence failure logs a warning but never blocks the tool call.

## Fail-safe computer-use without stealing focus

Computer-use is the highest-risk feature, so it is a mechanical fail-safe rather than an autonomy promise. A platform-agnostic core defines the `ComputerAction` enum (`Invoke`, `InputText`), logical selectors, and an executor trait; the Windows implementation drives UI Automation, and the non-Windows stub returns an explicit `NotSupported` instead of pretending to work (ADR-0045).

The plan runner executes actions sequentially and returns on the first error, so later actions never run after a failure — there are no half-executed plans. All interaction is background-only: `InvokePattern` and `ValuePattern` calls instead of synthetic mouse and keyboard events, so the user's foreground window is not hijacked. Text entry records the foreground window before and after and attempts a best-effort restore, and every input is followed by a mandatory readback; a mismatch is an error, never a reported success. The small `unsafe` Win32 surface is confined to one module with per-block SAFETY notes and a newtype wrapper for carrying window handles across threads.

A VLM screenshot fallback for scenes without a usable automation tree is planned, not shipped, and broad cross-app execution on locked-down third-party machines is still validated only in controlled demos. We do not claim fully autonomous operation.

## Zero-dependency engineering, enforced by gates

The offline build environment forced choices that became a philosophy. With `tracing-subscriber` and its appender unavailable, the logging layer is a hand-built `tracing::Subscriber`: level filtering, single-line rendering, UTC rolling files kept for seven days, and one secret-redaction chokepoint masking `sk-` keys and bearer tokens before anything is written (ADR-0016). A later layer adds a self-built span hierarchy and a JSON format behind `MERAK_LOG_FORMAT=json`, with redaction applied to the final rendered line so JSON output cannot leak what text output hides (ADR-0052).

Internationalization follows the same logic. Two locales do not justify `i18next` or `react-intl`. An English dictionary declared `as const` is the single source of truth, and the Chinese dictionary is typed as `Record<EnMessageKey, string>`, so a missing translation is a compile error; resolution falls back to English and then the raw key rather than rendering `undefined` (ADR-0054). A dependency-free CI script fails on hardcoded CJK copy outside the dictionaries, while technical identifiers — provider ids, MCP tool names, error codes, the Merak brand — are never translated.

A bundle-budget gate fails CI if the entry chunk, total JavaScript, CSS, or lazy markdown chunk exceed fixed gzip thresholds; relaxing a budget requires a new ADR (ADR-0051). The same gate family enforces SPDX license headers.

## Trust you can export, and what is not done

Checkpoints back the rollback promise two ways. Git worktrees shell out to the system git CLI rather than pulling in `git2`, use fixed refs that survive garbage collection, and verify rollback through a blob-manifest comparison — including forcing `autocrlf=false` so Windows line endings cannot corrupt byte identity (ADR-0037). Non-git snapshots stage into a temporary folder, publish with an atomic rename, and verify restoration byte-for-byte (ADR-0038). Every task also gets a causal audit chain exportable as chronological JSONL, linking approvals, denials, results, and checkpoint ids (ADR-0039). Search over 100+ local sessions stays under one second in the automated 120-session test via SQLite FTS5 trigram tokenization, with a LIKE fallback for short queries and zero new dependencies (ADR-0043).

Signed installers, the VLM fallback, broad real-machine cross-app computer-use, macOS and Linux computer-use, and external-provider end-to-end CI are roadmap items gated on signing secrets, clean hardware, and model access — tracked openly, not stubbed in the UI.

If this is the kind of agent client you want to run, the code and full ADR series are on GitHub. Try the approval flow on a real MCP tool, attempt to break the local server's path containment, and open issues with reproduction steps. Feedback on the hard-gate model, UIA reliability, and the zero-dependency trade-offs is what the next milestone needs.

- **GitHub:** [Screenshot: replace with the public repository URL]
- **Feedback:** [Screenshot: replace with issue tracker and community channel links]
