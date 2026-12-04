# CLAUDE.md

Guidance for Claude Code (and humans) working in this repository.

## What this project is

An open-source, cross-platform (macOS / Windows / Linux) tool that shows everything
listening on local ports, tells you *which project* owns each port, and lets you stop
it safely. It ships as a Rust core crate, a CLI, an MCP server for AI coding agents,
and a Tauri 2 tray app. MIT licensed, no telemetry, no accounts.

**Pivot in progress (2026-10-02):** the product is becoming "mission control for the
AI coding agents on your machine": live agent sessions and what they hold (Now), disk
used by agent data and safe cleanup (Reclaim), a cross-vendor session browser
(History), then usage (tokens only, no prices), config, and hygiene. Ports become a sub-view of Now. Order
and scope: `notes/pivot-roadmap.md` (the "Decision 2026-10-02" paragraph wins).

The name is **Yardmaster** (chosen 2026-10-03, replacing the placeholder `portkit`).
Keep it in as few places as possible (workspace `Cargo.toml`, crate names, binary
names, `tauri.conf.json`, `APP_NAME`); the only remaining `portkit` is the legacy
config folder that `Config::load` carries over once.

`docs/architecture.md` describes the code layout and invariants and is the only
published design doc. Private planning material (market research, v1 scope, weekly
schedule) lives in `notes/`, which is git-ignored; read it for context, never publish it.
Before working on project detection, agent attribution, safe kill, polling, or the
Tauri tray app, read `notes/reference-study-detection.md` and
`notes/reference-study-kill-and-app.md`: they are code studies of comparable
open-source tools (cloned under `notes/reference/`) with each borrowed idea marked by
source repo and license. Adapt only MIT/Apache material, with attribution in a code
comment; FSL and unlicensed repos are ideas-only.

## Repository layout

```
crates/core   yardmaster-core  — discovery, project detection, attribution, safe kill. No UI deps.
crates/agents yardmaster-agents — read-only vendor adapters (Claude Code, Codex, Gemini CLI,
                              OpenCode): sessions,
                              sizes, tokens from the files agents keep on disk; live
                              sessions, leftovers, `stop` (via core), and `prune`
                              (Reclaim: dry run, then a move to the system Trash
                              through yardmaster-space; restore and purge of the old
                              archive);
                              transcripts, full-text search, Markdown export (History);
                              tokens per day, project, model, Codex limits (Usage);
                              `config`: what each agent loads (MCP servers, skills,
                              rules + drift, hooks, permissions, findings), read-only;
                              `hygiene`: credentials left in transcripts and configs
                              (fingerprint + masked preview, never the value), and a
                              per-session action audit with risk flags, read-only;
                              `write`: the only path that changes what agents load
                              (copy an MCP server via each vendor's CLI, link skills
                              from ~/.agents/skills, install a skill from GitHub,
                              edit CLAUDE.md / AGENTS.md / GEMINI.md and fix drift;
                              dry run, apply, verify);
                              `health`: start a configured MCP server once on request
                              and list its tools.
crates/cli    yardmaster-cli   — `yardmaster` binary (clap). Thin wrapper over core.
crates/space  yardmaster-space — Reclaim v2: catalog of dev data (caches, Xcode, Android,
                              toolchains, editors, local models, build output), sizes,
                              growth history, clean plans, and the system-Trash mover.
crates/mcp    yardmaster-mcp   — `yardmaster-mcp` stdio MCP server (rmcp). Thin wrapper over core.
app/          yardmaster-app   — Tauri 2 tray app. Rust in src-tauri/ (workspace member),
                              React + TypeScript + Vite + Tailwind in src/.
site/         landing page (Vite + React + Tailwind, static dist/ for Cloudflare Pages);
                              captures of the real app via site/scripts/shots.mjs.
docs/         published docs (architecture, design system, release process).
packaging/    Homebrew formula/cask templates rendered by the release workflow.
scripts/      bump-version.sh.
notes/        git-ignored private research and planning.
```

## Commands

```bash
cargo build --workspace                 # build everything
cargo test --workspace                  # unit + integration tests
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all
cargo run -p yardmaster-cli -- list        # try the CLI
cargo run -p yardmaster-cli -- list --json
cargo run -p yardmaster-cli -- config       # what the agents on this machine load
cargo run -p yardmaster-cli -- hygiene      # credentials agents left on disk (masked)

cd app && pnpm install                  # once
pnpm build                              # required before cargo builds the workspace:
                                        # the app crate embeds app/dist at compile time
pnpm tauri dev                          # run the tray app with hot reload
pnpm dev                                # UI only, in a browser, with fixture data
pnpm typecheck
```

CI (`.github/workflows/ci.yml`) runs fmt, clippy with `-D warnings`, and tests on
Ubuntu, macOS, and Windows. Anything that fails CI is not done.

## Rules for Claude

- **Never commit, push, tag, or create PRs.** The maintainer does all git write
  operations by hand. Stage nothing. You may run read-only git commands.
- **Do not add dependencies casually.** Every new crate must be justified in the PR
  description / chat: what it does, license (MIT/Apache/BSD only), maintenance status.
  Avoid `kill-port` (npm, compromised history). Do not copy code from FSL-licensed
  `kagehq/port-kill` or the unlicensed `MuqiuPeng/PortManager`; they are references only.
- **Cross-platform is a requirement, not a nice-to-have.** Any OS-specific code goes
  behind `cfg` with a documented fallback. Do not shell out to `lsof`, `netstat`, or
  `ss` for discovery; use the OS socket tables via the `listeners` crate.
- **Safety invariant:** every process termination goes through the single engine in
  `yardmaster-core::kill` (protected-process list, identity re-check, SIGTERM → wait →
  verify → optional SIGKILL), reached only via `kill_safely` (a port's owner) or
  `stop_process_safely` (an agent session or its leftovers, via `yardmaster-agents::stop`).
  The CLI, MCP server, and app must not bypass it. The one exception is a child
  Yardmaster spawned itself and owns (the MCP server `health` starts, a vendor CLI or
  `git` that times out): it is ended with `Child::kill`, never by pid.
  Every client is graceful-only unless the caller explicitly asks to force (CLI
  `--force`, app second click, MCP `force: true`); the MCP server additionally refuses protected processes (no override) and
  servers owned by another live agent session (`crates/mcp/src/policy.rs`).
- **Deletion invariant:** Yardmaster never hard-deletes anything a user or a tool made.
  Every removal is a move into the system Trash through `yardmaster-space::trash` (the
  only mover: std renames into `~/.Trash` on macOS (home volume only), the
  freedesktop Trash on Linux, the `trash` crate on Windows), recorded in
  `data_dir()/reclaim/trash.jsonl` so the app can restore it. Two planners reach it, each
  dry run first (the plans cannot be built any other way), each re-checking every item
  before it moves and verifying afterwards:
  - agent data (transcripts, sidecars, leftovers, worktrees): `yardmaster-agents::prune`,
    `plan_prune` then `prune_safely`. It refuses live sessions (a live process or a write
    in the last 10 minutes); never touches memory, config, credentials, or OAuth files
    (the path whitelist in `prune::shape_ok`: one root and one path shape per item kind);
    a worktree moves only when git reports nothing uncommitted and a branch or tag holds
    its `HEAD`. Caches and worktrees extend `prune`, they do not get their own path.
  - dev data (package caches, Xcode, Android, toolchains, test browsers, editor caches,
    local models, project build output, Downloads): `yardmaster-space`, `plan_clean` then
    `clean_safely`. Only paths a catalog target resolves to, in that target's shape;
    refused when the owner app is running, a process works inside it, or it was written
    in the last 10 minutes; project build output only when a marker file names it and,
    inside a git repository, git ignores it. Items whose owner tracks them (simulator
    devices and runtimes, Android system images, Docker disks, the pnpm store) are
    "clean up elsewhere": shown and handed off, never moved.
  - owner commands (`yardmaster-agents::owner`, app only): the one exception where
    something is removed outside the Trash, by its owner's own command:
    `xcrun simctl delete unavailable` and `pnpm store prune`, nothing else. `plan_owner`
    runs the owner's read-only listing and the app shows the exact command and what it
    removes; only a click runs it (`run_owner` re-checks age, binary, list, and that the
    owner is not running, then lists again). Never in the background, never from the
    CLI or the MCP server; while developing, only fake binaries run it.
  The archive (`data_dir()/archive`) from before the Trash is still listed, restorable,
  and purgeable; `Archive::purge` stays the only hard delete, and only inside it. No
  client calls `fs::remove_*` on vendor or user directories directly.
- **Vendor-write policy.** Adapters never write vendor files. Every change to what an
  agent loads goes through `yardmaster-agents::write`: a dry run (`plan_mcp_copy`,
  `plan_skill_links`, `plan_skill_unlinks`; the plans cannot be built any other way),
  then apply, which re-checks each step, performs it, and verifies by reading again.
  Configuration changes run the vendor's own CLI (`claude mcp add`, `codex mcp add`,
  `gemini mcp add`, `opencode mcp add`); Yardmaster never edits `~/.claude.json`,
  `config.toml`, `settings.json`, `opencode.json`, or any other vendor config itself, and refuses agents without such
  a command. The one removal is Yardmaster's own server (`write::connect`):
  disconnect runs the vendor's `mcp remove` only for an entry that starts Yardmaster
  (`yardmaster-mcp`, or the app binary with `--mcp`), re-checked before it runs and
  verified after; agents without a remove command are refused with where to do it by
  hand. Connect is an MCP copy whose source is the running binary (never a
  translocated or disk-image path). The one exception is Claude Code's `statusLine.command` in
  `~/.claude/settings.json` (`write::statusline`), changed only when the user clicks
  "Set up" or "Undo setup": a dry run with a diff, a text edit of that one value (every
  other byte kept, the result must parse to the expected JSON), a backup in
  `data_dir()/rule-backups`, an atomic rename, and a read-back; the user's own command is
  kept inside a wrapper and restored byte for byte on undo; a relay added by hand is
  never removed. Skills are shared only as symlinks into `~/.agents/skills`: never copied,
  never replacing a real folder, and unlinking removes only a link that points into
  that folder. Transcripts are never edited. Nothing with environment values, headers,
  or a credential-shaped argument or URL is copied, so no secret reaches a command
  line. Skills are installed only from GitHub (`owner/repo[/path][@ref]`), cloned with
  `git clone --depth 1` with the user's and system git configuration, hooks, and
  credential helpers off, previewed (commit, `SKILL.md`, every file), and written to
  `~/.agents/skills/<name>` only when nothing is there; nothing from a skill is ever
  run. The one replacement is an update (`write::update`): only a skill whose GitHub
  source Yardmaster recorded at install (`data_dir()/skill-sources.json`) or the
  `skills` CLI recorded (`~/.agents/.skill-lock.json`, read, never written), checked
  only on request, with a dry run listing files added, changed, and removed and the
  `SKILL.md` diff; apply re-reads the folder (any change since refuses), moves the old
  folder to `data_dir()/skill-backups` (a move, never a delete), renames the new one
  in, and reads it back. Rule files (`CLAUDE.md`, `AGENTS.md`, `GEMINI.md` the inventory found, plain
  files only) change only after a diff preview, with a backup in
  `data_dir()/rule-backups`, an atomic rename, and a read-back. The MCP server has no
  write tools and no health check. Never run a write-capable vendor CLI
  against the real configuration while developing or testing (a shell alias can
  redirect `CLAUDE_CONFIG_DIR`): tests use fake binaries and temporary homes. Transcripts contain secrets: test fixtures are
  hand-written (`crates/agents/tests/fixtures/`), never copied from a real machine.
- **Claude Code limits policy** (`yardmaster-agents::claude_limits`, the fallback
  CodexBar uses, MIT, ideas only). Sources, picked in Settings: Auto (OAuth, then CLI,
  then Web), OAuth, CLI, Web, or Off (status line only). Every source writes the same
  `data_dir()/limits/claude.json` with its `source`; the statusLine relay (`limits
  relay`, by hand or the one-click setup above) keeps working beside them and keeps
  the window numbers and nothing else. The only other vendor usage endpoints are the
  Cursor and Codex ones below.
  - OAuth: GET `api.anthropic.com/api/oauth/usage?cedar_ember=1` (also returns the
    free limit resets and each model's weekly limit, e.g. Fable) with Claude Code's own sign-in,
    read from its credentials file or, on macOS, the Keychain through
    `/usr/bin/security` (Never / On open (default, `on_click`) / Always; "On open"
    reads it on a click or when the user opens the popover or main window while a
    fetch waits on it, never in the background). The token is held in memory only, never written, logged,
    or refreshed (a refresh would rotate Claude Code's own token); an expired one asks
    the user to run `claude`. HTTP goes through the system `curl` with `-q`, the URL
    and headers on stdin as a config (never on argv), `https` only, no redirects. A
    429 holds OAuth for its `Retry-After` (1–60 min, 5 min when absent).
  - CLI: runs `claude` under `script` in its own folder `data_dir()/claude-probe`
    with no tools, `--strict-mcp-config`, hooks off, types `/usage`, reads the
    screen, and ends its own child by handle. At most every 15 minutes in the
    background; a click always runs it. No `script` on Windows: reported, not faked.
    When the default profile shows the API-billing panel (no plan limits) and
    `CLAUDE_CONFIG_DIR` is unset, it tries once more with `CLAUDE_CONFIG_DIR` set to
    the Claude folder (only when `.claude.json` is there) and remembers which worked.
    Among several Keychain sign-ins, one with a plan and `user:profile` wins.
  - Web: a claude.ai `sessionKey` the user pastes, stored in
    `data_dir()/secrets/claude-session-key` (0600, atomic), sent only to `claude.ai`,
    never returned to the UI, never read from a browser's cookie store.
  - Background fetches follow the user's refresh setting. While the relay's reading
    is fresh they still run at most every 15 minutes (the relay has no plan or
    resets). A CLI reading keeps the previous plan, and its resets when under 24 h
    old. Any successful read clears the "Read sign-in" prompt. Tests use fake
    backends; never point them at the real Keychain, credentials, or network.
- **Cursor limits and Codex reset credits** (`yardmaster-agents::cursor_limits`,
  `codex_resets`, run by the app's `vendor_fetch` thread; CodexBar, MIT, ideas only).
  Both off by default, turned on in Settings → Limits (or Turn on in the popover).
  - Cursor: GET `cursor.com/api/usage-summary` with a `WorkosCursorSessionToken`
    cookie built from the token Cursor keeps in its own `state.vscdb` (read-only,
    never refreshed or written back) or from a cookie the user pastes, stored in
    `data_dir()/secrets/cursor-session-cookie` (0600, atomic), sent only to
    `cursor.com`, never returned to the UI, never read from a browser. Cursor 3.27+
    encrypts that token (Chromium safe storage); on macOS Yardmaster reads the
    "Cursor Safe Storage" password from the Keychain through `/usr/bin/security` under
    the same Keychain setting as Claude Code (On open by default), derives the key,
    decrypts in memory, and keeps only the derived key in memory until the app quits
    (dropped under Never); nothing is written or logged. Tests seal hand-made tokens
    with a hand-made password and use a fake Keychain.
  - Codex: GET `chatgpt.com/backend-api/wham/rate-limit-reset-credits` with the
    access token and account id from Codex's `auth.json` (never refreshed or
    written back; an expired one asks the user to run `codex`).
  - Same HTTP rules as the Claude OAuth source (system `curl`, stdin config,
    `https` only, no redirects, 429 hold). Background fetches follow the refresh
    setting, at most every 5 min (Cursor) and 30 min (resets), none under Manual.
    Stored readings hold percentages, counts, and dates only, never dollar amounts
    or a token; turning a source off removes its reading. Tests use temporary
    files and fake backends.
- **Gemini limits** (`yardmaster-agents::gemini_limits`, run by `vendor_fetch`;
  CodexBar, MIT, ideas only). One "Gemini" card from two sources, both off by default
  (Settings → Limits):
  - Gemini app: while Google's Gemini app (its Antigravity agent) runs, the CSRF token
    and ports in its own `~/.gemini/antigravity/daemon/hub_<port>.json` are used for
    a Connect JSON POST to `127.0.0.1` only (`Http::post_local`: loopback, no proxy,
    self-signed certificate accepted only there). Quota and plan name are read; the
    account e-mail is never read. No Google OAuth file, Keychain item, or encrypted
    client store is opened.
  - gemini.google.com: a `Cookie` header the user pastes, stored in
    `data_dir()/secrets/gemini-cookie` (0600, atomic), sent only to
    `gemini.google.com`, never returned to the UI, never read from a browser.
  - agy CLI (`yardmaster-agents::gemini_agy`, part of the Gemini app source: one
    Settings switch covers both, the source as a whole is off by default; the app's
    local server is asked only while the app is open, agy only while it is closed, so a
    closed app is a normal state and never an error): while the Gemini app is
    closed, runs the `agy` binary that ships inside it (`Gemini.app/Contents/Helpers/agy`,
    else `agy` on PATH) as `agy -p /usage --output-format json`, in its own folder
    `data_dir()/gemini-probe`, with `AGY_CLI_DISABLE_AUTO_UPDATE=true`, stdin closed,
    and `open`/`xdg-open`/`BROWSER` stubbed so a failed sign-in can never open a
    browser; output capped at 1 MiB, ended by handle after 90 s. agy uses its own
    sign-in, which Yardmaster never reads; a missing or signed-out agy is reported as a
    setup state (`CliSetup`), which the Limits card turns into a "Connect CLI" guide
    (run agy once in Terminal and sign in). The report's text is never echoed. Unix only; Windows is
    reported, not faked. Tests use a fake runner and a fake `agy` script.
  - A bucket that is full with no reset time is a group the plan lacks (Google lists
    Claude + GPT for every account) and is left out, also from a stored reading.
  - Same `curl` rules as above (stdin config, no redirects, 429 hold). Background
    fetches follow the refresh setting, at most every 5 min (app), 15 min (web), and
    15 min (agy, only while the app is closed), none under Manual. A failed source
    keeps its last windows; a source turned off loses them. Tests use fake backends.
- **Secret values never leave the scanner.** `yardmaster-agents::hygiene` reports a
  credential as a kind, a key name, a fingerprint, and a preview with the value masked;
  no client, log, test, or report may carry the value itself. The scan record
  (`hygiene::scans`, `data_dir()/hygiene/scans.json`, 0600, atomic) keeps fingerprint,
  kind, confidence, label, and counts only (never a value, preview, key, or path);
  agent-filtered scans are not recorded. Only the app writes it: the CLI
  (`hygiene --since-last`) and the MCP server (`check_secrets {since_last}`) read it to
  mark new credentials and never record a run, so they cannot move the app's
  baseline. The scheduled scan (off by default) notifies
  with a count only, never credential text. Purging or redacting a
  transcript on disk is not implemented and needs its own policy first (transcripts
  are vendor files).
- **No telemetry, no network calls** except features the user explicitly triggers
  or chooses in Settings (an MCP health check of a remote server, fetching a skill
  from GitHub, the Claude Code limits source, Cursor limits, Gemini limits, and Codex reset credits
  above; later an update check), each
  documented. A health check starts only on a click or command,
  hands a server's environment values to that child alone (never to a log, a report,
  or a command line), sends no credentials to a remote server, and stops within 10 s.
  Skill-repo search (`yardmaster-agents::skill_search`, Config → Skills → Add a skill):
  one GET to `api.github.com/search/repositories`, sent only for text the user types
  into that box (at least 2 characters, after a pause of 450 ms, never for text that
  already reads as `owner/repo`), with no token or credential, through the system
  `curl` rules of `claude_limits::http` (config on stdin, `https` only, no redirects,
  10 s timeout). Results are names, descriptions, and star counts; choosing one only
  fills the source box. A 403 or 429 shows GitHub's rate-limit message and nothing is
  retried. Tests use a fake `Http`.
- Keep the core crate free of Tauri, tokio-heavy, or UI dependencies.
- **One config file.** Labels, pins, hidden ports, extra protected names, and app
  settings live in `yardmaster_core::Config` (OS config dir, `YARDMASTER_CONFIG_DIR` overrides
  it for tests). Do not add per-client preference files.

## Code standards

Rust
- Edition 2021, stable toolchain (`rust-toolchain.toml`). `unsafe` is forbidden
  workspace-wide.
- Clippy `pedantic` is enabled as warnings and CI treats warnings as errors. Fix the
  lint; only `#[allow]` with a one-line reason when the lint is genuinely wrong.
- No `unwrap()` / `expect()` in library or binary code. Tests may use them.
- Public items in `yardmaster-core` need doc comments (`missing_docs` is on). Document
  `# Errors` on fallible functions.
- Errors: `thiserror` enums in `core`, `anyhow` at binary boundaries only.
- Prefer small, pure functions with unit tests over large stateful ones. Tests live in
  a `#[cfg(test)] mod tests` at the bottom of the file, integration tests in `tests/`.
- Run `cargo fmt` before declaring work done.

TypeScript / React (app)
- Strict TypeScript, no `any`. Functional components, hooks, no class components.
- UI state is derived from snapshots sent by the Rust side; the frontend never
  computes port facts on its own. Labels live in `app/src-tauri/src/view.rs` (ports)
  and `app/src-tauri/src/sessions.rs` (agent sessions).
- `app/src/types.ts` mirrors the serde shapes by hand; update it when a core type
  changes. `app/src/lib/ipc.ts` is the only module that talks to Tauri.
- Anything the WebView may do is listed in `app/src-tauri/capabilities/default.json`;
  prefer a Rust command over widening a capability.
- Visual changes follow `docs/design.md`: tokens in `styles.css`, primitives in
  `components/ui.tsx`, one accent, no pills, no new colours without a reason. Sizes
  are tokens (`text-title`, `text-meta`, …), never `text-[13px]`, so the text-size
  setting keeps working. Row actions live once in `app/src/lib/actions.tsx` (detail
  panel and context menu). Appearance settings reach the DOM only through
  `hooks/useAppearance.ts`.

Commits (for the maintainer): Conventional Commits, e.g. `feat(core): detect git
branch for cwd`, `fix(cli): handle empty cwd on Windows`.

## Working with subagents

The top-level Claude session is the decision maker: it scopes the task, designs the
data model and invariants, writes the security-sensitive parts itself (anything that
touches secrets, `kill`, `prune`, vendor files), reviews what comes back, and runs the
final build / clippy / test pass. Mechanical, well-specified work goes to subagents on
a cheaper model (Sonnet) by default; the maintainer does not need to ask for this each
time. Rules:

- Split by file ownership: no two agents edit the same file at the same time. Tell
  each agent exactly which files are theirs and which are off limits.
- Give each agent the exact types and signatures to use, the verification commands
  (`cargo clippy … -D warnings`, `cargo test`, `cargo fmt`, `pnpm typecheck && pnpm
  build` for the app), the "never commit" rule, and ask for real output in the report.
- Scaffold compiling placeholders only to unblock parallel agents, and replace them
  within the same task; nothing placeholder-shaped is ever left in the tree.
- Verify the agents' claims before reporting done: run the workspace checks yourself,
  try the result on real data once, and read the sensitive parts.
- Disk hygiene (each worktree with its own `target/` costs 1–10 GB):
  - Give a worktree agent a build folder outside the repo (`CARGO_TARGET_DIR=$TMPDIR/target-<name>`)
    and the shared `CARGO_HOME=$TMPDIR/cargo-home`. When it is done, it deletes its
    build folder and says so in its report.
  - Prefer no worktree when the agents' files do not overlap; file ownership already
    keeps them apart.
  - Once a worktree's work is in `main`, the main session saves anything uncommitted as
    a patch under `notes/` and gives the maintainer the cleanup commands. The sandbox
    cannot write `.git/worktrees`, so the maintainer runs them:
    `git worktree remove --force .claude/worktrees/<name>`, `git branch -D worktree-<name>`,
    `git worktree prune`.
  - At the end of a multi-agent task, list `.claude/worktrees` and `$TMPDIR/target-*`.
    Nothing from that task stays behind unless the maintainer asked for it.

## Workflow expectations

- **v0.2 is gated.** Work on v0.2 ("the yard": tunnels, containers, databases,
  simulators, dev-disk cleanup; see `notes/yard-expansion-2026-11-09.md`) starts only
  when the maintainer explicitly says so. When asked for "the next task" without a
  version, ask first whether they mean v0.1 work (dogfood fixes, release prep) or v0.2;
  never pick v0.2 on your own, and never delegate v0.2 work to a subagent unasked.
  Exception (the maintainer, 2026-12-04): dev-disk cleanup ships now as Reclaim v2
  (`notes/reclaim-v2-plan.md`, phases R0–R8); Claude commits each verified phase to
  `main` (no trailer, no push). Tunnels, containers, databases, and simulators in Now
  stay gated.
- Before implementing, read `docs/architecture.md` and the relevant module.
- Show a short plan for anything touching more than two files, then implement fully
  (no placeholders, no TODO-driven stubs).
- After changes: build, clippy, test, and run the CLI once. Report the actual output.
- Update `docs/architecture.md` when adding a module or changing an invariant.
