# yardmaster (placeholder name)

> See, name, and safely stop everything running on your local ports — and let your AI
> coding agents do the same without fighting over port 3000.

[![CI](https://github.com/baristanriverdi/yardmaster/actions/workflows/ci.yml/badge.svg)](https://github.com/baristanriverdi/yardmaster/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

**Status: 0.1.0 pre-release.** Everything below works today on macOS, Windows, and
Linux. Signed builds, a Homebrew tap, and the final name are coming.

<!-- ![Yardmaster demo](docs/demo.gif) — recorded per docs/release.md §5 -->

```
┌──────┬───────┬────────────────────────────┬──────────────────────┬────────────┬────────┬───────────────────────────────────────┬─────────┬───────┐
│ PORT ┆ PID   ┆ PROCESS                    ┆ PROJECT              ┆ FRAMEWORK  ┆ BRANCH ┆ AGENT                                 ┆ MEM     ┆ SCOPE │
╞══════╪═══════╪════════════════════════════╪══════════════════════╪════════════╪════════╪═══════════════════════════════════════╪═════════╪═══════╡
│ 3000 ┆ 33746 ┆ node ⚠ agent session ended ┆ istanbul-travel-blog ┆ Next.js 14 ┆ main   ┆ Claude Code #062ad61d (session ended) ┆ 76.7 MB ┆ LAN   │
└──────┴───────┴────────────────────────────┴──────────────────────┴────────────┴────────┴───────────────────────────────────────┴─────────┴───────┘
```

## Why

- `lsof -i :3000` again? You should not need to remember it, and nothing should poll it
  every two seconds either. Yardmaster reads the OS socket tables directly.
- Port 3000 is taken, but by *which* project, on *which* branch, and is it safe to kill?
  Yardmaster reads the manifest, the git head, and the process tree, not just the name.
- Claude Code, Cursor, and Codex start dev servers, forget them, and fight over ports.
  Yardmaster says which agent session started what, whether that session is still alive,
  and refuses to let one agent kill another's server.
- "Kill" should mean SIGTERM, wait, verify the port is free, and only then, if you say
  so, SIGKILL. Databases, Docker, editors, and OS services are refused by default.

## Three ways to use it

**Tray app** (macOS, Windows, Linux). A menu-bar icon with the number of listening
ports. Click it or press `Alt+Shift+P`: live list with project, framework, branch,
agent badge, and orphan warnings; open in browser, copy port, reveal folder, stop.
Pin, label, or hide ports; get notified when a dev server appears or is left behind;
launch at login. About 33 MB of memory and under half a percent CPU while hidden.

**CLI** (`yardmaster`).

```bash
yardmaster list                 # dev ports with project, framework, branch, agent
yardmaster list --all           # include system daemons and editors
yardmaster whois 3000           # everything known about one port (or why it is bound)
yardmaster kill 3000            # SIGTERM, wait, verify; --force to escalate
yardmaster clean                # dry-run list of orphaned dev servers; --yes stops them
yardmaster focus <pid>          # bring a running agent session's terminal to the front (exact tab where possible)
yardmaster limits               # Codex's newest plan limits (5-hour, weekly), no scan
yardmaster free-port            # first free port in 3000-3999
yardmaster --json list          # machine-readable, secrets redacted
yardmaster config               # MCP servers, skills, rules, hooks, permissions agents load; --what, --project
yardmaster mcp copy figma       # add a server to the other agents via their own `mcp add`; dry run unless --yes
yardmaster skills link --all    # share ~/.agents/skills with each agent as symlinks; dry run unless --yes
yardmaster hygiene              # credentials agents left in transcripts and config files; exits 2 on a high-confidence one
yardmaster audit <session-id>   # what one session did: commands, files, URLs, risky actions; --risky
yardmaster settings             # where labels, pins, and extra protected names live
```

**MCP server** (`yardmaster-mcp`) for Claude Code, Cursor, Codex, and anything else that
speaks MCP.

```bash
claude mcp add yardmaster -- yardmaster-mcp                 # Claude Code
# other clients: { "mcpServers": { "yardmaster": { "command": "yardmaster-mcp" } } }
```

Tools: `list_ports`, `whois`, `get_free_port`, `kill_port`, `wait_for_port`,
`my_footprint`, `get_usage`, and two read-only ones: `get_config` (what the agents load:
MCP servers, skills, rule files and drift, hooks, permissions, findings; `what`, `project`)
and `audit_session` (every tool call of a session with risk flags, commands, files
written; your own session by default; `session_id`, `risky_only`).
`kill_port` is graceful unless the agent passes `force`, and it refuses protected
processes and any server that a *different, still-running* agent session started, so
two agents on one machine cannot kill each other's work.

## Install

Pre-built binaries for every release are on the
[Releases](https://github.com/baristanriverdi/yardmaster/releases) page: CLI + MCP
archives for macOS (Apple Silicon, Intel), Linux (x86_64, arm64), and Windows, plus the
tray app as a macOS DMG, Windows installer, and Linux deb/AppImage.

```bash
# Homebrew (tap goes live with the first tagged release)
brew tap baristanriverdi/tap
brew install yardmaster                # CLI + MCP server
brew install --cask yardmaster-app     # tray app

# From source
cargo install --git https://github.com/baristanriverdi/yardmaster yardmaster-cli yardmaster-mcp
```

Until builds are signed, macOS will warn about an unidentified developer for the tray
app; right-click → Open once.

## How it compares

From public READMEs as of September 2026; corrections welcome.

| | Yardmaster | Port Kill | PortNanny | Ports / Seeports (Mac App Store) | Raycast Port Manager |
|---|---|---|---|---|---|
| Platforms | macOS, Windows, Linux | macOS, Windows, Linux | macOS | macOS | macOS |
| License | MIT | FSL-1.1 (non-compete) | MIT | proprietary, paid | MIT (extension) |
| AI-agent attribution | yes, with session liveness and cross-agent refusal | yes | yes | no | no |
| Safe kill (graceful → verify, protected list) | yes, force is always a second step | – | yes | – | kill only |
| CLI + MCP server | yes, one shared core | yes | yes | no | no |
| Discovery without spawning `lsof` | yes (OS socket tables) | no | yes (libproc) | – | – |

"–" means the README does not say.

## What it does not do (yet)

Docker container names for `com.docker.backend` ports, port reservation, named
`*.localhost` domains with HTTPS (use [portless](https://github.com/vercel-labs/portless)
or localias), tunnels, process logs. See the roadmap in
[docs/architecture.md](docs/architecture.md). No telemetry, no accounts, no network
calls, ever.

## Build from source

Requires Rust stable, Node 22+, pnpm, and the
[Tauri 2 prerequisites](https://v2.tauri.app/start/prerequisites/) for the tray app.

```bash
(cd app && pnpm install && pnpm build)   # the app crate embeds app/dist at compile time
cargo build --workspace
cargo test --workspace
cd app && pnpm tauri dev                 # tray app with hot reload
```

See [CONTRIBUTING.md](CONTRIBUTING.md) for conventions,
[docs/architecture.md](docs/architecture.md) for the design and invariants, and
[docs/release.md](docs/release.md) for how releases are cut.

## License

MIT. See [LICENSE](LICENSE).
