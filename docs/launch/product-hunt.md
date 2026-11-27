# Product Hunt Launch Pack — Merak

All posting is manual. This document prepares every field and asset; a human
uploads them on launch day. Do not schedule or auto-post anything. Product Hunt
field limits change over time, so verify the live character counters before
submitting and trim to fit rather than abbreviating technical terms.

## Name

Merak

## Tagline (under 60 characters)

Primary:

> Local-first AI agent workbench with hard approval gates

Character count: 55, within the 60-character limit.

Alternates if the primary is taken:

- "A 30 MB local AI agent desk you stay in control of" (50)
- "Watch, approve, and roll back every AI agent step" (52)

## Short description

One-sentence description (under 260 characters; current length about 140):

> Merak is a local-first desktop workbench for AI agents — multi-provider chat, MCP tools, a replayable step timeline, human approval that cannot be bypassed for risky actions, checkpoint rollback, and Windows computer-use, all in a Tauri 2 app built to stay under 30 MB.

## Maker comment (first person, about 150 words)

Post this as the first comment from the maker account immediately after launch.

> Hi everyone, I'm the maker of Merak. I kept hitting the same wall with AI agent clients: either my data lived in someone else's browser runtime, or a heavy desktop app could call powerful tools behind a spinner with no real way to stop it. Merak is the workbench I wanted instead.
>
> It runs fully local-first — SQLite on your machine, telemetry off by default, keys in your system vault — and four actions (payments, sent messages, deletions, commits) always require your approval, in every mode. Trusted-tool shortcuts never override those hard gates. Every step is a typed, replayable timeline node, checkpoints roll back byte-identically, and the audit chain exports to JSONL.
>
> It's built with Tauri 2, Rust, and React 19, with a hand-rolled UI and almost no convenience dependencies so the installer stays tiny. This is an M1 trusted MVP: signed builds and the VLM computer-use fallback are roadmap, labeled as such. I'd love your toughest feedback on the approval model and Windows computer-use reliability.

## Five feature bullet lines

1. **Hard approval gates** — payments, messages, deletes, and commits always pause for a human verdict; no grant or mode can bypass them.
2. **Local-first by default** — SQLite storage, zero forced telemetry, keys in the system keyring, and MCP path containment that blocks symlink and junction escapes.
3. **Typed replayable timeline** — every agent step is a persisted Rust node with status and duration, replayed through the same pipeline as live events.
4. **Byte-identical rollback** — git worktree checkpoints and directory snapshots verify restoration file-by-file instead of assuming success.
5. **Fail-safe Windows computer-use** — background UI Automation actions that never steal focus, with mandatory readback and a hard stop on the first failure.

## Suggested topics and tags

- Developer Tools
- Artificial Intelligence
- Productivity
- Open Source
- Privacy
- GitHub (where relevant as a linked topic)
- Windows

Primary tag suggestions if the form accepts free-form tags: `local-first`,
`ai-agents`, `mcp`, `tauri`, `rust`, `privacy`, `desktop-app`,
`developer-tools`. Keep "AI Agents" and "Developer Tools" as the two lead
topics if only a limited number can be selected.

## Launch-day checklist (all manual)

### Before submission

- [ ] Preflight runbook in [README.md](./README.md) is fully green, including license files and the version tag.
- [ ] Repository is public and the README renders correctly.
- [ ] All gallery images and GIFs use demo data only; no real keys, names, paths, or conversations appear.
- [ ] F16 privacy badges are visible in the settings screenshot.
- [ ] Every asset matches the exact dimensions below and is compressed within platform limits.
- [ ] The tagline and description fit the live character counters.
- [ ] A maker account with a real profile is available, and at least one teammate is on standby to answer comments.

### At launch

- [ ] Create the product manually at 00:01 Pacific Time on launch day to capture the full voting day.
- [ ] Upload the logo, gallery, and social preview in the order given by the shot list.
- [ ] Paste the short description and maker comment verbatim; do not paste this internal checklist.
- [ ] Add the GitHub repository, website, and a feedback link.
- [ ] Post the maker comment first, then invite only people with a genuine interest in the project; do not run vote rings or paid upvotes.
- [ ] Keep launch-day claims aligned with M1 scope; if asked about signed builds or VLM, point to the roadmap honestly.

### After launch

- [ ] Answer every technical question the same day, reusing the honest replies in [hacker-news.md](./hacker-news.md) where the question overlaps.
- [ ] File bugs from comments as GitHub issues and thank reporters by name.
- [ ] Record comment themes for the launch retrospective; do not edit the listing to overstate shipped scope.

## Screenshot and GIF asset list with dimensions

Product Hunt currently recommends a 16:10 gallery at 1270 x 790 px. Verify the
live uploader requirements before export; if the platform changes the ratio,
re-export from the source captures rather than stretching. Use the filenames
from [screenshot-shotlist.md](./screenshot-shotlist.md).

| Asset                               | Purpose                                | Exact dimensions and format guidance                                                                                                                                   |
| ----------------------------------- | -------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| App logo / icon                     | Square product mark                    | 200 x 200 px, PNG with transparent background; keep padding inside a safe zone so it survives circular crops.                                                          |
| Gallery hero                        | First image shown in the gallery       | 1270 x 790 px, PNG or high-quality JPEG; 16:10; this is the three-pane workbench overview.                                                                             |
| Gallery image 2 — approval dialog   | Hard-gate story                        | 1270 x 790 px PNG; capture the non-dismissible dialog with a sensitive action labeled.                                                                                 |
| Gallery image 3 — timeline          | Replayable typed steps                 | 1270 x 790 px PNG; show node status, duration, and a selected tool node.                                                                                               |
| Gallery image 4 — checkpoints       | Byte-identical rollback                | 1270 x 790 px PNG; show checkpoint list and diff/rollback controls with demo files.                                                                                    |
| Gallery image 5 — privacy and audit | Trust story with F16 badges            | 1270 x 790 px PNG; settings view showing telemetry off, privacy badges, and JSONL export.                                                                              |
| Gallery image 6 — local MCP grants  | Containment story                      | 1270 x 790 px PNG; show the empty-by-default grant table and a denied/audited attempt.                                                                                 |
| Optional GIF — approval flow        | Motion proof of the gate               | 1270 x 790 px, GIF or MP4 where the form accepts video; target under 5 MB and under 15 seconds; show request, non-dismissible dialog, Allow/Deny, and the audit entry. |
| Optional GIF — computer-use         | Background UIA without focus theft     | 1270 x 790 px, under 5 MB and under 20 seconds; demo only the controlled Notepad or browser scenario; label it as a controlled demo.                                   |
| Social share preview                | Link unfurl when the listing is shared | 1200 x 630 px PNG, 1.91:1; large short headline plus the workbench hero; leave platform-safe margins for overlay UI.                                                   |

Every visual that does not yet exist is a placeholder. Mark them in the draft
listing as `[Screenshot: ...]` or `[GIF: ...]` and never ship a broken image.
Computer-use footage must show only the controlled, approved scenario and must
not be edited to imply full autonomy. Unsigned builds must not be presented with
a verified-publisher badge or equivalent visual language.
