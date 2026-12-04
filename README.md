<div align="center">

<!-- logo: replaced when the new brand lands (site redesign T3) -->
<a href="https://getyardmaster.app">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="site/public/icon-256.png">
    <source media="(prefers-color-scheme: light)" srcset="site/public/icon-256.png">
    <img alt="Yardmaster" src="site/public/icon-256.png" width="96">
  </picture>
</a>

# Yardmaster

**Mission control for the AI coding agents on your machine.**

[![CI](https://github.com/bartan34/yardmaster/actions/workflows/ci.yml/badge.svg)](https://github.com/bartan34/yardmaster/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/bartan34/yardmaster?style=flat-square)](https://github.com/bartan34/yardmaster/releases)
[![License: MIT](https://img.shields.io/github/license/bartan34/yardmaster?style=flat-square)](LICENSE)
![Platforms](https://img.shields.io/badge/platform-macOS%20%7C%20Windows%20%7C%20Linux-informational?style=flat-square)

[Website](https://getyardmaster.app) · [Docs](https://getyardmaster.app/docs) · [Install](#install) · [CLI](https://getyardmaster.app/docs/reference/cli/) · [MCP](https://getyardmaster.app/docs/reference/mcp/) · [Contributing](CONTRIBUTING.md)

<!-- hero: replaced by new captures after Reclaim v2 and the Usage rework land (T10) -->
![Yardmaster demo: the Now, Reclaim, History, Usage, Config, and Hygiene tabs](docs/demo.gif)

</div>

## What it is

Yardmaster shows which AI coding agents are running on your machine, what they hold,
what they cost in tokens, and what they left behind. It reads the files the agents
already keep on disk. It comes as a tray app (menu-bar popover and main window), a CLI
(`yardmaster`, every command takes `--json`), and an MCP server your agents can ask. It is MIT licensed, has no telemetry and no
accounts. The app's only request on its own is reading Claude Code's plan limits with
Claude Code's own sign-in (Settings → General → Limits, "Status line only" turns it off);
every other network feature is off until you turn it on.

**Status: pre-release.** No public release yet. Builds are unsigned, so macOS warns about
an unidentified developer until they are signed.

## Features

| | What you get | Docs |
|---|---|---|
| **Now** | Live agent sessions, working or waiting for you, with their project, worktree, processes, and listening ports. Stop a session or a port safely. | [Now](https://getyardmaster.app/docs/features/now/) |
| **Usage and limits** | Tokens per day, project, and model (no prices). Plan limits for Claude Code (read by default), Codex, Cursor, and Gemini (each opt-in). | [Usage](https://getyardmaster.app/docs/features/usage/) |
| **Reclaim** | What development left on your disk: package caches, Xcode and Android data, toolchains, editor caches, local models, project build output, old installers, and agent transcripts and worktrees. Each item is safe, review first, or left to its owner. Everything moves to the system Trash after a preview and can be put back. Growth history; auto clean is off by default. | [Reclaim](https://getyardmaster.app/docs/features/reclaim/) |
| **Hygiene** | Credentials agents left in transcripts and config files, shown masked, never the value. Scheduled scan, risky actions, per-session audit. | [Hygiene](https://getyardmaster.app/docs/features/hygiene/) |
| **Config** | What each agent loads: MCP servers (health check, copy between agents), skills (search, install, update, link), rule files and drift. | [Config](https://getyardmaster.app/docs/features/config/) |
| **History** | Sessions across agents, full-text search, Markdown export, and the command to resume one. | [History](https://getyardmaster.app/docs/features/history/) |

## Supported agents

| Agent | History | Usage | Live in Now | Reclaim | Config | Copy MCP servers to it |
|---|---|---|---|---|---|---|
| Claude Code | yes | yes | yes | yes | yes | yes |
| Codex | yes | yes | yes | yes | yes | yes |
| Gemini CLI | yes | yes | yes | yes | yes | yes |
| OpenCode | yes | yes | yes | no (one shared database) | yes | yes |
| Cursor | yes | no (nothing on disk) | `cursor-agent` only | yes | yes | no (no add command) |
| Antigravity | yes | yes (no model names) | no | no | MCP servers only | no (no add command) |
| Pi | yes | yes | yes | yes | yes | yes |
| Qwen Code | yes | yes | yes | yes | yes | yes |
| Kimi Code | yes | yes | yes | no (indexed folders) | yes | no (no add command) |

Other agents and editors (Copilot CLI, Aider, Windsurf, Zed, and more) get ports and
processes attributed by process signature, without sessions.

## Install

```bash
brew tap bartan34/tap
brew install yardmaster                # CLI + MCP server
brew install --cask yardmaster-app     # tray app (macOS)
```

<details>
<summary>Downloads from Releases</summary>

CLI and MCP archives for macOS (Apple Silicon, Intel), Linux (x86_64, arm64), and
Windows, plus the tray app as a macOS DMG, a Windows installer, and Linux deb and
AppImage, on the [Releases](https://github.com/bartan34/yardmaster/releases) page.
Until builds are signed, macOS asks you to right-click the app and choose Open once.
More in the [install guide](https://getyardmaster.app/docs/getting-started/install/).
</details>

<details>
<summary>From source with cargo</summary>

```bash
cargo install --git https://github.com/bartan34/yardmaster yardmaster-cli yardmaster-mcp
```

The tray app also needs Node 22+, pnpm, and the Tauri 2 prerequisites; see
[CONTRIBUTING.md](CONTRIBUTING.md).
</details>

## Quick start

```bash
yardmaster now                       # live agent sessions and what each holds
yardmaster whois 3000                # what holds a port, and what to do about it
yardmaster usage --by project        # tokens per project (--by day, model, agent, ...)
yardmaster limits                    # plan limits that were read (nothing is fetched)
yardmaster reclaim                   # what development left on this disk (read-only)
yardmaster reclaim --clean           # dry run: the safe items that would go to the Trash
yardmaster prune                     # dry run: old agent data that could go to the Trash
yardmaster trash                     # what Yardmaster moved to the Trash; `trash restore` puts it back
yardmaster hygiene                   # credentials left on disk, masked
yardmaster config                    # what each agent loads
```

Commands that change files show a dry run first and need `--yes`. The full list is in
the [CLI reference](https://getyardmaster.app/docs/reference/cli/).

## Connect the MCP server

Give your agents the same view you have:

```bash
claude mcp add yardmaster -- yardmaster-mcp
codex mcp add yardmaster -- yardmaster-mcp
# other clients: { "mcpServers": { "yardmaster": { "command": "yardmaster-mcp" } } }
```

It has 16 tools: `list_ports`, `whois`, `get_free_port`, `kill_port`, `wait_for_port`,
`my_footprint`, `get_usage`, `get_limits`, `get_config`, `audit_session`,
`check_secrets`, `check_rules`, `check_skills`, `doctor`, `search_history`, and
`disk_footprint` (what fills the disk and what is safe to remove; the agent asks you to
clean in the app or with `yardmaster reclaim --clean`).
`kill_port` is graceful unless the agent passes `force`, and it refuses protected
processes (databases, Docker, editors, OS services), other users' processes, and
servers started by a different live agent session. The server has no write tools: it
cannot change configuration, install skills, edit rules, or move or delete files. See the
[MCP reference](https://getyardmaster.app/docs/reference/mcp/).

## Safe by design

- **One kill engine.** Every stop goes through a protected-process list, an identity
  re-check, SIGTERM, a wait, and a verify. SIGKILL needs a second, explicit step.
- **Trash, not delete.** Cleanup only moves files to the system Trash, after a dry run,
  and records them so you can restore. Live sessions, running owner apps, and recent
  writes are refused. The one exception is two owner commands in the app,
  `xcrun simctl delete unavailable` and `pnpm store prune`: the app shows the command and
  what it removes, and runs it only on a second click; what they remove skips the Trash.
- **Vendor CLIs only.** Agent configuration changes through each agent's own `mcp add`
  command. The one vendor-file edit is Claude Code's `statusLine.command`, when you click
  "Set up": dry run, backup, and an exact undo.
- **Masked secrets.** The scanner reports a kind, a key name, a fingerprint, and a masked
  preview. The value never leaves it.
- **No telemetry, no accounts.** The app reads Claude Code's plan limits from
  Anthropic with Claude Code's own sign-in unless you choose "Status line only" in
  Settings. Every other request is opt-in: Cursor limits, Codex reset credits, Gemini
  limits, GitHub skill search and install, and the health check of a remote MCP server.

More in [Safety](https://getyardmaster.app/docs/safety/) and
[docs/architecture.md](docs/architecture.md).

## Contributing

Small, focused pull requests are the easiest to review. See
[CONTRIBUTING.md](CONTRIBUTING.md) and the
[good first issues](https://github.com/bartan34/yardmaster/labels/good%20first%20issue).
The website and docs live in this repo under `site/`, so fixing a page needs no Rust
build. Questions: [Discussions](https://github.com/bartan34/yardmaster/discussions) and
[SUPPORT.md](SUPPORT.md).

## Security

Report vulnerabilities privately, as described in [SECURITY.md](SECURITY.md). Do not
attach real transcripts or credentials to reports.

## Acknowledgements

Yardmaster adapts ideas and tables from MIT and Apache-2.0 projects, credited in the
code comments where they are used: [CodexBar](https://github.com/steipete/CodexBar)
(plan limit sources), portman, PortNanny, chrisstampar/ports, WhatThePort, PortPilot,
runhq, portiye, fkill, portless, and am-i-vibing (port discovery, project and agent
detection, redaction, and safe stop).

## License

MIT. See [LICENSE](LICENSE).
