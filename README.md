# Merak

> Local-first, lightweight desktop workbench for AI agents — aggregate multiple CLI/MCP
> agents behind one GUI, watch every step, approve risky actions, roll back to checkpoints, and
> drive your own computer safely.

Merak is a [Tauri 2.x](https://tauri.app) desktop application built with a Rust core and a
React + TypeScript frontend. It targets Windows first (installer goal ≤ 30 MB) with a
cross-platform Rust core and WebView shell. Data stays on your machine by default: no mandatory
telemetry, no cloud VM, and explicit gates before an agent can take high-impact actions.

## Why Merak

- **Lightweight & local-first** — a small Tauri installer, optional fully-offline operation,
  zero mandatory telemetry, and data that does not leave the machine unless you allow it.
- **Safe, interruptible automation** — a tiered approval gate with four non-bypassable hard
  gates (payment, sending messages, deletion, commits), git-worktree and directory-snapshot
  checkpoints with byte-identical rollback, and a full audit trail.
- **Protocol-based aggregation** — not locked to one model or agent. MCP client and an
  in-process local MCP server are first-class; the shell and the agent runtime are separable.
- **Trust through visibility** — a typed step timeline, per-task audit chains, and (on Windows)
  background UI Automation computer-use with fail-safe stopping.

## Privacy posture

Merak shows its privacy commitments as explicit badges in **Settings → Data & privacy**. The
safe defaults are all on the local side; turning a capability on changes the badge honestly
instead of hiding the shift:

- ![No telemetry](https://img.shields.io/badge/telemetry-none-success) — no mandatory
  telemetry; `telemetry_enabled` defaults to off.
- ![Local-first](https://img.shields.io/badge/data-local--first-success) — no outbound data
  sync while data egress is off (the default).
- ![Not for training](https://img.shields.io/badge/model%20training-not%20used-success) — your
  content is never used for model training or improvement unless you explicitly opt in.

Every toggle change is written to the auditable `config_update` log. The same promises power
the launch kit under [`docs/launch/`](docs/launch).

## Features

| Area                   | What it does                                                                                                                                                                      |
| ---------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Multi-provider chat    | Configure several model providers, switch the active provider, and stream responses. Falls back to a mock provider until one is configured.                                       |
| Sessions & search      | SQLite-backed sessions and messages, FTS5/trigram full-text search with a short-query LIKE fallback, pagination, and soft archive/restore.                                        |
| Step timeline          | Strongly-typed plan/tool/observation/artifact nodes emitted from Rust, persisted per session and replayed on reload.                                                              |
| Approval gate          | Hard-gated sensitive actions, request/decide/deny over an IPC event chain, a non-dismissible approval dialog, and persisted "always allow" grants that never override hard gates. |
| Checkpoints            | Git-worktree checkpoints (CLI-based, no `git2`) and generic directory snapshots with staging + atomic publish and byte-for-byte rollback verification.                            |
| MCP                    | A reconnecting stdio MCP client plus an in-process local MCP server with a lexical + physical containment allowlist and denial auditing.                                          |
| Computer-use (Windows) | A fail-safe UIA action executor (invoke / set-value) behind a sandbox policy pre-gate; cross-app end-to-end runs are demonstrated in-process and on clean machines.               |
| Audit & privacy        | Query/export JSONL audit events, per-task audit chains, privacy toggles for data egress and model training (default off), and redacted rolling logs.                              |
| Shell & i18n           | Responsive three-pane shell, custom title bar, tray residency and a global hotkey, WCAG 2.2 AA focus/ARIA baseline, and English-first UI with a `zh-CN` dictionary.               |

## Tech stack

- **Shell:** Tauri 2.x (Rust), WebView2 on Windows, custom borderless title bar.
- **Core (Rust):** modular `src-tauri/src/core` (sessions, storage/migrations, policy, timeline,
  checkpoints, snapshots, audit, logging, computer-use) and `mcp` runtime; `rusqlite` for
  storage, `specta` + `tauri` for type-safe IPC bindings, `windows` crate for Win32/UIA.
- **Frontend:** React 19, TypeScript, Vite, no UI framework dependency — hand-rolled design
  tokens and components; `react-markdown` is lazy-loaded to protect the entry bundle.
- **Quality:** `cargo test/clippy/fmt`, Vitest + Testing Library, Playwright + axe for browser
  E2E, SPDX license-header and bundle-budget gates, and a hardcoded-copy i18n gate in CI.

## Project layout

```
src/                React frontend (features, components/ui, lib/i18n, lib/ipc, test)
e2e/                Playwright browser E2E with an in-page Tauri shim + axe checks
scripts/            Zero-dependency Node gates (license headers, bundle budget, i18n hardcode)
src-tauri/src/
  core/             Domain modules: session, storage, policy, timeline, checkpoint, audit, ...
  mcp/              MCP client runtime, approval gate/registry, local server backend
  ipc/              Tauri/specta commands, DTOs, system (tray/hotkey) wiring
  examples/         UIA spike and in-process computer-use demos
docs/               ADRs (adr/), setup log (setup.md), design tokens, compliance notes
research/           Product brief, competitive analysis, milestone breakdowns
.github/workflows/ CI matrix (Windows full gate + packaging; macOS/Ubuntu cargo check)
```

## Developing

Prerequisites: Node ≥ 22.12 with pnpm 12, a stable Rust toolchain (see
`rust-toolchain.toml`), and the Tauri 2 system dependencies for your platform. On Windows the
repo ships `.toolchain/cargo-*.bat` wrappers that pin MSVC, the Windows SDK resource compiler,
and an in-repo temp junction.

```sh
pnpm install

# Frontend
pnpm lint:web        # tsc --noEmit && eslint && prettier --check
pnpm test            # Vitest + Testing Library
pnpm e2e             # Playwright + axe (run `pnpm e2e:install` once)
pnpm dev             # Vite dev server

# Rust core (from the repo root on Windows, use .toolchain/cargo-e2e-rc.bat)
cargo test --no-fail-fast
cargo clippy --all-targets -- -D warnings
cargo fmt --all -- --check

# Repository gates
pnpm license:check
pnpm bundle:budget
pnpm check:i18n-hardcode

# Desktop app
pnpm tauri:dev
pnpm tauri:build
```

### Internationalization

User-visible copy lives in `src/lib/i18n` (`en.ts` is the single source of truth; `zh-CN.ts`
is a `Record<EnMessageKey, string>` so missing translations fail the type check). Components call
`useI18n().t(key, params?)`; technical identifiers (provider ids, error/action codes, brand
names, runtime data) are never translated. The `check:i18n-hardcode` gate fails if shipped
source contains Chinese literals outside the dictionaries (comments and the dev-only
`StyleGuide` are excluded; an inline `i18n-ignore` marker covers intentional exceptions).

## Documentation

- Architecture and decisions: [`docs/adr/`](docs/adr) (each significant change has an ADR).
- Build/setup log and environment caveats: [`docs/setup.md`](docs/setup.md).
- Product and milestone context: [`research/`](research).
- Contributing and issue/PR conventions: [`CONTRIBUTING.md`](CONTRIBUTING.md).

## Licensing

Merak uses an open-core dual license. The core is available under the MIT License
([`LICENSE`](LICENSE)); enterprise/advanced modules are offered under the Functional Source
License ([`LICENSE-FSL.md`](LICENSE-FSL.md)) or a commercial license. See
[`CONTRIBUTING.md`](CONTRIBUTING.md) and the ADRs for the boundary and the third-party license
report (`pnpm license:check` / the generated third-party license document).

## Status

The project is tracking milestone M1 (the trusted-MVP phase). Some capabilities — full
cross-app computer-use on locked-down machines, signed releases, VLM screenshot fallback, and
external-provider E2E — depend on clean hardware, signing secrets, or model access and are
explicitly tracked as such rather than stubbed in passing tests.
