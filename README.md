# portkit (placeholder name)

> See, name, and safely stop everything running on your local ports — and let your AI
> coding agents do the same without fighting over port 3000.

**Status: pre-alpha.** The cross-platform CLI lists ports with project, framework,
git branch, and AI-agent attribution, and stops processes safely. The tray app shows the
same list live from the menu bar with pins, labels, notifications, a global shortcut,
launch-at-login, and open, copy, reveal, and stop actions. The MCP server gives Claude
Code, Cursor, Codex, and friends the same view plus a kill that refuses protected
processes and other agents' servers. Packaging and a release are next.

## Why

- `lsof -i :3000` again? You should not need to remember it.
- Port 3000 is taken, but by *which* project, and is it safe to kill?
- Claude Code, Cursor, and Codex start dev servers, forget them, and fight over ports.
  Nothing tells you which agent spawned what.
- Existing menu-bar apps are macOS-only, poll `lsof` every few seconds, and stop at
  "list and kill".

## Planned for v1

- Live port list with project name, framework, git branch, cwd, uptime, CPU, memory.
- AI-agent attribution badges and orphan detection.
- Safe kill: SIGTERM → verify → SIGKILL, protected list for databases and OS services.
- Tray app for macOS, Windows, Linux with notifications, pins, labels, global shortcut.
- CLI and MCP server sharing the same core.
- No telemetry, no account, MIT.

## Try the CLI today

```bash
cargo run -p portkit-cli -- list            # dev ports with project, framework, branch, agent
cargo run -p portkit-cli -- list --all      # include system daemons and editors
cargo run -p portkit-cli -- whois 3000      # everything known about one port
cargo run -p portkit-cli -- kill 3000       # SIGTERM, verify, then SIGKILL; refuses databases etc.
cargo run -p portkit-cli -- free-port       # first free port in 3000-3999
cargo run -p portkit-cli -- --json list     # machine-readable, secrets redacted
cargo run -p portkit-cli -- clean           # dry-run list of orphaned dev servers; --yes stops them
cargo run -p portkit-cli -- config          # where labels, pins, and extra protected names live
```

Example:

```
┌──────┬───────┬────────────────────────────┬──────────────────────┬────────────┬────────┬───────────────────────────────────────┬─────────┬───────┐
│ PORT ┆ PID   ┆ PROCESS                    ┆ PROJECT              ┆ FRAMEWORK  ┆ BRANCH ┆ AGENT                                 ┆ MEM     ┆ SCOPE │
╞══════╪═══════╪════════════════════════════╪══════════════════════╪════════════╪════════╪═══════════════════════════════════════╪═════════╪═══════╡
│ 3000 ┆ 33746 ┆ node ⚠ agent session ended ┆ istanbul-travel-blog ┆ Next.js 14 ┆ main   ┆ Claude Code #062ad61d (session ended) ┆ 76.7 MB ┆ LAN   │
└──────┴───────┴────────────────────────────┴──────────────────────┴────────────┴────────┴───────────────────────────────────────┴─────────┴───────┘
```

## Give your AI agent the same view (MCP)

```bash
cargo install --path crates/mcp             # installs `portkit-mcp`
claude mcp add portkit -- portkit-mcp       # Claude Code; Cursor/Codex: {"command": "portkit-mcp"}
```

Tools: `list_ports`, `whois`, `get_free_port`, `kill_port`, `wait_for_port`. `kill_port` is
graceful unless the agent passes `force`, and it refuses databases, Docker, editors, OS
services, other users' processes, and any server that a *different, still-running* agent
session started, so two agents on one machine cannot kill each other's work.

## Run the tray app from source

Requires Rust (stable), Node 22+, pnpm, and the
[Tauri 2 prerequisites](https://v2.tauri.app/start/prerequisites/) for your OS.

```bash
cd app && pnpm install && pnpm tauri dev
```

A menu-bar icon appears with the number of listening ports. Click it or press
`Alt+Shift+P` for the list; Escape hides it. Pin ports to the top, give them labels, hide
the noisy ones, and get a notification when a new dev server appears or an agent leaves
one behind. Everything is stored in one JSON config file shared with the CLI.

## Development

```bash
(cd app && pnpm install && pnpm build)   # the app crate embeds app/dist at compile time
cargo build --workspace
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

See [CLAUDE.md](CLAUDE.md) for conventions and [docs/architecture.md](docs/architecture.md)
for the code layout.

## License

MIT
