# Yardmaster

> Mission control for the AI coding agents on your machine: what is running, what it
> holds, what it left behind, and what each agent loads, from the files the agents
> already keep on disk.

[![CI](https://github.com/baristanriverdi/yardmaster/actions/workflows/ci.yml/badge.svg)](https://github.com/baristanriverdi/yardmaster/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

**Status: pre-release.** Everything below works today on macOS, Windows, and Linux with
Claude Code, Codex, Gemini CLI, OpenCode, Cursor (the editor's agent and `cursor-agent`),
Antigravity, Pi, Qwen Code, and Kimi Code sessions. Models such as DeepSeek, Kimi, or
Qwen used through any of them are counted per model and per provider in Usage. Signed
builds are coming.

| Agent | History, search, audit | Usage (tokens) | Live in Now | Reclaim | Config | Copy MCP servers to it |
|---|---|---|---|---|---|---|
| Claude Code | yes | yes | yes | yes | yes | yes |
| Codex | yes | yes | yes | yes | yes | yes |
| Gemini CLI | yes | yes | yes | yes | yes | yes |
| OpenCode | yes | yes | yes | no (one shared database) | yes | yes |
| Cursor | yes | no (none on disk) | `cursor-agent` only | yes | yes | no (no add command) |
| Antigravity | yes | yes (no model names) | no | no | MCP servers | no (no add command) |
| Pi | yes | yes | yes | yes | yes | yes |
| Qwen Code | yes | yes | yes | yes | yes | yes |
| Kimi Code | yes | yes | yes | no (indexed folders) | yes | no (no add command) |

![Yardmaster demo: the Now, Reclaim, History, Usage, Config, and Hygiene tabs](docs/demo.gif)

## What it shows

| Tab | Question it answers |
|---|---|
| **Now** | Which agent sessions are running, working or waiting for you, in which project and worktree, and which ports, dev servers, and child processes each one holds. One click brings a session's terminal to the front; ended sessions' leftovers can be stopped safely. |
| **Reclaim** | What development left on your disk: package caches, Xcode (DerivedData, archives, device support, simulators), Android emulators and system images, toolchains, test browsers, editor caches, local models, container disks, project build output, old installers in Downloads, and agent transcripts and worktrees. Each item is *safe* (re-created on demand), *review first*, or *clean up elsewhere* (its owner tracks it). Quick clean, a page per target, a growth chart, and an optional scheduled clean. Everything moves to the system Trash after a preview, and Put back undoes it. |
| **History** | Every session across vendors, full-text search, a readable transcript, Markdown export, and the command to resume it. |
| **Usage** | Tokens per day, agent, project, model, model provider, and session, and Claude Code's and Codex's plan limits with alerts at 80 % and 95 %. Token counts only: Yardmaster shows no prices. |
| **Config** | What each agent loads: MCP servers, skills, rule files (`CLAUDE.md`, `AGENTS.md`, `GEMINI.md`) and whether they drifted apart, hooks, permissions, and what deserves a look. Check that an MCP server starts and answers, copy a server to the other agents, install a skill from GitHub and share it, edit a rule file or fix drift, each with a preview first. |
| **Hygiene** | Credentials agents left in transcripts, tool output, and config files (shown masked, never the value), and a per-session audit of commands run, files written, and risky actions. |

Ports are a view inside Now: every listening port with its project, framework, branch,
and the agent session that started it, and a safe stop (SIGTERM, wait, verify, then
SIGKILL only if you ask).

## Install

```bash
# Homebrew (macOS and Linux)
brew tap baristanriverdi/tap
brew install yardmaster                # CLI + MCP server
brew install --cask yardmaster-app     # tray app (macOS)
```

Pre-built binaries are on the
[Releases](https://github.com/baristanriverdi/yardmaster/releases) page: CLI and MCP
archives for macOS (Apple Silicon, Intel), Linux (x86_64, arm64), and Windows, and the
tray app as a macOS DMG, a Windows installer, and Linux deb and AppImage. Until builds
are signed, macOS warns about an unidentified developer the first time; right-click →
Open once.

```bash
# From source (Rust stable)
cargo install --git https://github.com/baristanriverdi/yardmaster yardmaster-cli yardmaster-mcp
```

## Three ways to use it

**Tray app.** A menu-bar icon with a popover for what is running now, and a main window
with the six tabs above (⌘1 to ⌘6). It lists sessions waiting for you in the tray menu,
notifies when a dev server is left behind or a Codex limit is close, and launches at
login if you want. `Alt+Shift+P` opens it from anywhere.

**CLI** (`yardmaster`). Every command takes `--json`.

```bash
# Now
yardmaster now                       # live agent sessions, what they hold, their terminal and worktree
yardmaster focus <pid|session-id>    # bring a session's terminal to the front (exact tab where possible)
yardmaster end <session-id>          # stop a session gracefully; --force to escalate
yardmaster sweep                     # leftovers of ended sessions; dry run unless --yes
yardmaster list                      # listening ports with project, framework, branch, agent
yardmaster whois 3000                # what holds a port and what to do about it
yardmaster kill 3000                 # SIGTERM, wait, verify; --force to escalate
yardmaster free-port --stable        # the same free port for this folder every time
yardmaster label 3000 "web"          # name a port; pin, unpin, hide, unhide work the same way

# Reclaim
yardmaster reclaim                   # dev data by group and target, and how safe each is to remove
yardmaster reclaim --target npm-cache --items   # one target's items; an `elsewhere` target prints its owner's command
yardmaster reclaim --clean           # dry run of moving the safe items to the Trash; --yes moves them
yardmaster prune --older-than 30d    # agent sessions, leftovers, worktrees; dry run unless --yes
yardmaster trash                     # what Yardmaster moved to the Trash; `trash restore <batch>` puts it back
yardmaster archive                   # batches from before the Trash: list, restore, or empty

# History and usage
yardmaster sessions                  # every session, newest first
yardmaster search "migration"        # full-text search across transcripts
yardmaster export <session-id>       # one session as Markdown
yardmaster usage --by model          # tokens per day, agent, project, model, or session
yardmaster limits                    # Claude Code's and Codex's plan limits, no scan
yardmaster limits relay --install   # set up Claude Code's status line relay (dry run; --yes applies)

# Config
yardmaster config                    # MCP servers, skills, rules and drift, hooks, permissions, findings
yardmaster mcp check figma           # start the server once, list its tools, stop it; --all
yardmaster mcp copy figma            # add a server to the other agents via their own `mcp add`
yardmaster skills add anthropics/skills/pdf   # preview a skill from GitHub; --yes installs it
yardmaster skills search pdf          # find skill repositories on GitHub; `skills show <name>` for an installed one
yardmaster skills link --all         # share ~/.agents/skills with each agent as symlinks
yardmaster rules fix ./CLAUDE.md     # make CLAUDE.md import AGENTS.md, with a backup
yardmaster rules edit ./AGENTS.md --from new.md   # replace a rule file, with a diff and a backup

yardmaster settings set theme dark  # app settings from the CLI; `settings keys` lists them

# Hygiene
yardmaster hygiene                   # credentials left on disk (masked); exits 2 on a high-confidence one
yardmaster audit <session-id>        # what one session did; --risky
```

Every command that changes something prints a dry run and needs `--yes`.

**Claude Code's limits.** Claude Code keeps its 5-hour and weekly limits off disk and
hands them only to your status line (Pro and Max plans). To see them in Yardmaster, add
one line to your status line script after `input=$(cat)`:

```bash
printf '%s' "$input" | yardmaster limits relay || true
```

It keeps the percentages and reset times and nothing else, in Yardmaster's data folder.
No status line yet? Use `yardmaster limits relay --print` as its command; it prints
`5h 13% · 7d 12%`. Settings → General shows the same line with the app's own path.
Yardmaster never edits Claude Code's settings. The other agents keep no limits on disk,
so Yardmaster shows none for them.

**MCP server** (`yardmaster-mcp`), so your agents can ask the same questions.

```bash
claude mcp add yardmaster -- yardmaster-mcp
codex mcp add yardmaster -- yardmaster-mcp
# other clients: { "mcpServers": { "yardmaster": { "command": "yardmaster-mcp" } } }
```

Tools: `list_ports`, `whois`, `get_free_port`, `kill_port`, `wait_for_port`,
`my_footprint`, `get_usage`, `get_limits`, `get_config`, `audit_session`, `doctor`,
`check_secrets`, `check_rules`, `check_skills`, `search_history`, and `disk_footprint`
(what dev data fills the disk and what is safe to remove; read-only, so the agent asks
you to clean in the app or with `yardmaster reclaim --clean`). `kill_port` is graceful
unless the agent passes `force`, and it refuses protected processes and any server that
a different, still-running agent session started, so two agents on one machine cannot
stop each other's work. The MCP server has no tools that change configuration, install
skills, edit rules, or move or delete files.

## What it will and will not touch

- **Agent configuration** changes only through each vendor's own command (`claude mcp
  add`, `codex mcp add`, `gemini mcp add`, `opencode mcp add`, `qwen mcp add`, `pi mcp
  add`). Yardmaster never edits `~/.claude.json`, `config.toml`, `settings.json`,
  `opencode.json`, or `mcp.json` itself, never replaces a server of the same name, and
  never copies a server that carries environment values, headers, or credentials.
- **Skills** are installed from GitHub only (`owner/repo`, `owner/repo/path`, `@ref`,
  or a github.com URL) into `~/.agents/skills/<name>`, after a preview of the commit,
  `SKILL.md`, and every file. An existing skill is never replaced, and nothing from the
  skill runs. Agents get it as a symbolic link.
- **Rule files** (`CLAUDE.md`, `AGENTS.md`, `GEMINI.md`) are changed only after a diff
  preview; the old file is backed up first, the new one is written atomically and read
  back.
- **Files** are never deleted. Everything Reclaim removes moves to the system Trash
  (the Recycle Bin on Windows) after a preview, is listed on the Trash page, and goes
  back with Put back. Each item is checked again just before it moves: nothing moves
  while its owner app runs, a process works inside it, or it changed in the last 10
  minutes. Agent data skips live sessions and never includes memory, config, or
  credentials; a worktree moves only when git has all of its work; project build output
  only when a marker file names it and git ignores it. Simulator devices and runtimes,
  Android system images, Docker disks, and the pnpm store are left to their owners.
- **Two owner commands** are the exception: in the app, a click on Run… shows the
  exact command and what it removes, and only a second click runs `xcrun simctl delete
  unavailable` or `pnpm store prune`. What they remove does not go to the Trash. Never
  in the background, and never from the CLI or the MCP server.
- **The old archive** (agent data cleaned before the Trash) can still be restored;
  emptying it is the only hard delete in Yardmaster.
- **Processes** stop through one engine: a protected list (databases, Docker, editors,
  OS services), an identity re-check, SIGTERM, wait, verify, and SIGKILL only on a
  second, explicit step. The health check ends only the server it started itself.
- **Secrets** found by the scanner are reported as a kind, a key name, a fingerprint, and
  a masked preview, never the value.
- **Network:** none by default. No telemetry, no accounts. The only requests are the
  ones you start or turn on: checking a remote MCP server (no credentials sent),
  searching for and fetching a skill on GitHub, and the plan-limit sources you choose
  in Settings → Limits (Claude Code, Cursor, Gemini, Codex reset credits). Reclaim
  makes no requests.

## Build from source

Requires Rust stable, Node 22+, pnpm, and the
[Tauri 2 prerequisites](https://v2.tauri.app/start/prerequisites/) for the tray app.

```bash
(cd app && pnpm install && pnpm build)   # the app crate embeds app/dist at compile time
cargo build --workspace
cargo test --workspace
cd app && pnpm tauri dev                 # tray app with hot reload
```

`pnpm --dir app dev` runs the UI alone in a browser with fixture data;
`pnpm --dir site demo-gif` re-records `docs/demo.gif` from it.

See [CONTRIBUTING.md](CONTRIBUTING.md) for conventions,
[docs/architecture.md](docs/architecture.md) for the design and invariants, and
[docs/release.md](docs/release.md) for how releases are cut.

## License

MIT. See [LICENSE](LICENSE).
