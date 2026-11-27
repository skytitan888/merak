# Reddit Launch Pack — Merak

Two separate posts, written differently on purpose. r/rust gets an engineering
post about architecture and trade-offs; r/LocalLLaMA gets a local-privacy and
self-hosting post with the Rust details kept light. Post manually, from an
account that has normal history, and read each subreddit's current rules before
submitting. Do not cross-post the same text.

---

## r/rust

### Framing and rule awareness

r/rust is skeptical of marketing and of "I built a wrapper" posts. Lead with
the Rust-specific engineering: typed IPC, trait seams, fail-closed design, test
discipline, and ADRs. If the subreddit currently confines self-promotion to a
weekly megathread, post there instead of the main feed and say so honestly.
Disclose that you are the author.

### Title

`Merak: a Tauri 2 + Rust local-first AI agent workbench — hard approval gates, typed timeline, fail-safe UIA executor`

### Body (about 250 words)

> I've been building Merak, a local-first desktop workbench for AI agents, and wanted to share the Rust side rather than the pitch.
>
> The core is a Rust library crate with a thin Tauri 2 binary; the React 19 frontend only talks to it through Tauri commands and events whose TypeScript types specta generates, so DTO drift is a compile error. Modules — policy, storage and migrations, timeline, checkpoints, snapshots, audit, logging, computer-use, and the MCP runtime — sit behind narrow traits.
>
> The part I'd most like reviewed is the approval kernel. Sensitive tools are classified by a pure function with fixed priority, and four classes (payment, send_message, delete, commit) are hard-gated: even a persisted trusted-tool grant is never consulted for them. A Deny returns before the backend call, with tests asserting the call count stays at zero. The UI decision rides a oneshot channel through an `ApprovalRegistry`; if the receiver drops, the verdict converges to Deny. The prompter is a trait, so the whole chain is testable with fail-closed scripted doubles.
>
> Other details: timeline nodes are typed structs persisted as JSON in SQLite and replayed through the same upsert path as live events; checkpoints shell out to git instead of git2 and re-verify byte identity after rollback; the Windows computer-use executor is UIA-only and background, with mandatory readback and first-error stop, while the non-Windows stub returns `NotSupported`; logging is a hand-built `tracing::Subscriber` because the offline cache lacked tracing-subscriber, with one secret-redaction chokepoint.
>
> It's M1, so signed builds, the VLM fallback, and macOS/Linux computer-use are explicit roadmap. ADRs and tests are in the repo. Critique welcome, especially on the oneshot registry and the unsafe UIA boundaries.

### Comment-reply snippets

1. **Question: "Why not just use git2?"**

   > Mainly dependency weight in an offline, size-constrained build. We shell to the system git CLI with `-C`, fixed `refs/merak/<id>` refs so snapshots survive gc, and inline identity flags so there's no global-config dependency. The trade-off is process orchestration and parsing, which we isolated behind a `run_git` seam with an error variant. The important invariant is independent of the client anyway: after `reset --hard` and `clean -fd` we re-read `git ls-files -s` and diff the full blob manifest, so a rollback can never report success on a byte mismatch.

2. **Question: "How do you test the UIA code without flaky UI tests everywhere?"**
   > Pure logic — action plans, selectors, error mapping, the fail-stop runner — is tested on every platform with no Win32 dependency. The Windows UIA tests run in-process serialized behind a global `UIA_TEST_LOCK` because UIA's STA affinity gave intermittent `E_FAIL` under parallel runs; we treated that as a test-harness constraint rather than hiding it. Physical input synthesis is out of scope for M1, and cross-app demos run on a separate real-machine path, never in CI. The `unsafe` surface is one module, no raw-pointer parameters, with SAFETY comments per block.

---

## r/LocalLLaMA

### Framing and rule awareness

r/LocalLLaMA cares about local inference, privacy, BYOK, and not being spammed by
vendors. Frame Merak as a local control plane for the models people already run
(including Ollama), not as a model or a hosted service. Mention that there is no
bundled model and no model markup. Check the current self-promotion rules; if a
tag or megathread is required, use it, and stay in the comments to answer
questions rather than dropping links elsewhere.

### Title

`A local-first desktop workbench for your agents (Ollama + BYOK), where risky actions always require your approval`

### Body (about 250 words)

> I wanted one place to run agent workflows against the models I already use locally and remotely, without another Electron app holding my keys or phoning home, so I built Merak.
>
> It is a Windows-first desktop app (Tauri 2, targeting an installer at or below 30 MB) that talks to OpenAI, Anthropic, any OpenAI-compatible endpoint, and local Ollama. There is no bundled model and no model markup — you bring your own keys and runtime. Everything is stored in local SQLite: sessions, messages, step history, checkpoints, and the audit log. Telemetry is off by default with no reporting code behind the switch today, and keys go through the system keyring rather than plain config.
>
> The privacy-relevant part is control, not just storage. When an agent calls a tool that would pay, send a message, delete something, or commit, a hard approval dialog blocks the call regardless of mode or saved permission; dropping the request defaults to deny. The built-in local MCP server is deny-all until you grant a specific tool and directory, and it checks paths both lexically and physically, so a symlink or junction can't reach outside the granted folder. Every action lands in a per-task chain exportable to JSONL, and checkpoints roll directories back with byte-level verification.
>
> Honest status: this is an M1 trusted MVP. Installers aren't signed yet, the vision-model screenshot fallback is planned but unbuilt, and cross-app desktop control is demonstrated only in controlled Windows scenarios — I'm not claiming autonomous PC control. Search over 100+ local chats runs under a second in the automated test via SQLite FTS5.
>
> Happy to answer questions about local setup, Ollama configuration, or what stays on-device.

### Comment-reply snippets

1. **Question: "Does this phone home or require an account?"**

   > No account and no cloud service. It is a local desktop app with a local SQLite database; the only network calls are the provider requests you configure yourself, including localhost Ollama. The telemetry setting defaults to off and currently has no upload implementation at all — the toggle exists for the settings model, and there's a test pinning the safe default. API keys are stored via the system keyring/local vault, and the logger has a redaction chokepoint that masks `sk-` keys and bearer tokens before anything is written to disk.

2. **Question: "Can I run 100 percent offline with Ollama and local MCP tools?"**
   > Yes, with one honest boundary. Chat and agent sessions can run fully against a local Ollama endpoint, and the in-process MCP server runs inside the app — no extra subprocess or loopback hop — with a default-empty grant table, so local filesystem tools stay denied until you allow a specific tool and scope. The boundary is computer-use: the Windows UIA executor works locally, but the planned VLM screenshot fallback for screens without a usable automation tree isn't built yet, so some visual tasks will have to wait for that milestone rather than silently fail.
