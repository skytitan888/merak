# Show HN Launch Pack — Merak

Post manually, once. Hacker News punishes reposts and marketing tone, so the
body is technical, self-critical, and short on adjectives. Submit as a Show HN
link to the public repository or landing page, then add the body as the first
comment only if the submission form does not accept a text post directly.

## Title options (choose one)

1. `Show HN: Merak – local-first AI agent workbench in Rust with non-bypassable approval gates`
2. `Show HN: Merak – a sub-30 MB Tauri desktop for MCP agents, with hard approval and rollback`
3. `Show HN: Merak – watch, approve, and roll back every step an AI agent takes on your PC`

Guidance: option 1 is the most distinctive claim and is the recommended choice;
option 2 leads with size and protocol; option 3 is the plain-language fallback.
Keep the `Show HN:` prefix exactly and do not add version numbers or hype words.

## Body (about 300 words)

> Merak is a local-first desktop workbench for AI agents, built with Tauri 2, Rust, and React 19. It aggregates OpenAI, Anthropic, OpenAI-compatible endpoints, and local Ollama, plus MCP tools, behind one GUI. Windows is first; the shell targets three platforms.
>
> The core idea: an agent that can spend money, send messages, delete files, or commit code should never do so on inference alone. Four action classes — payment, send_message, delete, commit — sit behind hard gates that always reach a human, in every mode. A "trusted tool" grant can auto-allow ordinary calls but is never consulted for a hard-gated one. A Deny returns before the backend is invoked, and dropping the UI request channel converges to Deny rather than a silent allow. The dialog cannot be dismissed with Escape, the backdrop, or the close button.
>
> How it works: the Rust core owns policy, storage, the step timeline, checkpoints, audit, and a UI Automation executor; IPC is typed end-to-end with specta-generated TypeScript. Timeline nodes are typed Rust structs persisted to SQLite and replayed through the same pipeline as live events. Checkpoints use git worktrees or directory snapshots and verify rollback byte-for-byte, and the per-task chain exports as JSONL. The in-process local MCP server is deny-all by default with lexical and physical path containment, so symlink and junction escapes fail closed. Computer-use runs in the background via UIA patterns without stealing focus, with mandatory readback and a stop on first failure.
>
> What is not done: this is an M1 trusted MVP. Installers are not code-signed, the VLM screenshot fallback is unbuilt, broad cross-app computer-use is validated only in controlled demos, and macOS/Linux computer-use is deferred. No autonomy claims, no fabricated benchmarks — the 30 MB installer and 2 s cold start are targets; FTS5 search under one second for 100+ sessions is covered by an automated test.
>
> Feedback I'd most value: is the hard-gate model the right boundary, where does UIA break on real apps, and which zero-dependency choices look like reinventing the wheel? Source and ADRs are linked.

## Likely tough comments and drafted honest replies

### Tough comment 1 — "Yet another AI chat wrapper. How is this different from Lobe Chat or Cherry Studio?"

> Fair question, and both are good products. The difference is the safety and audit layer, not the chat surface. Merak is a workbench for _agents calling tools_, with a real interceptor in the MCP runtime: the four hard-gated actions are blocked before the backend call, the verdict rides a oneshot channel that fails closed, and every decision lands in an exportable audit chain. Checkpoints verify rollback byte-for-byte, and the local MCP server is deny-all with dual lexical/physical path containment. It is also Tauri rather than Electron, with a hand-rolled UI and CI budget gates, because staying small is a product constraint here. If you only want multi-model chat, the existing apps are great; Merak is aimed at people who want to let agents act on their machine and still be able to prove what happened.

### Tough comment 2 — "Keyword-based sensitive-action classification is trivially bypassed. Your security model is theater."

> You are right that keyword matching is not the end state, and the ADR says so explicitly: the classifier is a documented M1 placeholder, with tool annotations and metadata planned as the source of truth and the classifier demoted to a fallback. Two things matter in the meantime. First, the default posture is strict — ordinary tools still require approval unless explicitly granted, and grants re-read from disk on every adjudication with fail-closed behavior on any config error. Second, the four hard gates cannot be consumed by any trust grant, so even a misclassification downward still leaves the human-in-the-loop machinery intact for anything the policy engine marks sensitive. The bypass research is exactly the kind of issue I hope gets opened against the classifier so the annotation work is prioritized correctly.

### Tough comment 3 — "Homegrown logging, homegrown i18n, no git2 — this is NIH and will rot. Why not use standard crates?"

> Some of this was forced by an offline build environment where tracing-subscriber and its appender were not available in the locked cache, so the logging subscriber is a small, tested implementation with one redaction chokepoint rather than a fork of a framework. The i18n call is deliberate: two locales did not justify i18next's weight and plugin surface, and typing the Chinese dictionary against the English key type turns missing translations into compile errors. git2 was avoided to keep the dependency tree small; the system git CLI is called with fixed refs and explicit line-ending handling, and byte-identity is re-verified after rollback. Every one of these choices is recorded in an ADR with the rejected alternatives, and each is small enough to replace behind its trait seam if the constraints change. "Will rot" is a legitimate risk, which is why the interfaces are narrow and the behavior is pinned by tests rather than convention.

## Posting notes

- Submit once; if it gets no traction, do not delete and repost.
- Reply as a named person, disclose that you are the maker when asked, and never argue with a downvote.
- If a question exposes a real bug, thank the commenter, file a GitHub issue in-thread, and do not promise a fix date.
- Keep every claim aligned with M1 scope; route signed-build, VLM, and platform questions to the roadmap rather than improvising.
