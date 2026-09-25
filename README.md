# portkit (placeholder name)

> See, name, and safely stop everything running on your local ports — and let your AI
> coding agents do the same without fighting over port 3000.

**Status: pre-alpha.** The cross-platform CLI already lists ports with project,
framework, git branch, and AI-agent attribution, and stops processes safely. Tray app
and MCP server are next.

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
```

Example:

```
┌──────┬───────┬────────────────────────────┬──────────────────────┬────────────┬────────┬───────────────────────────────────────┬─────────┬───────┐
│ PORT ┆ PID   ┆ PROCESS                    ┆ PROJECT              ┆ FRAMEWORK  ┆ BRANCH ┆ AGENT                                 ┆ MEM     ┆ SCOPE │
╞══════╪═══════╪════════════════════════════╪══════════════════════╪════════════╪════════╪═══════════════════════════════════════╪═════════╪═══════╡
│ 3000 ┆ 33746 ┆ node ⚠ agent session ended ┆ istanbul-travel-blog ┆ Next.js 14 ┆ main   ┆ Claude Code #062ad61d (session ended) ┆ 76.7 MB ┆ LAN   │
└──────┴───────┴────────────────────────────┴──────────────────────┴────────────┴────────┴───────────────────────────────────────┴─────────┴───────┘
```

## Development

```bash
cargo build --workspace
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

See [CLAUDE.md](CLAUDE.md) for conventions and [docs/architecture.md](docs/architecture.md)
for the code layout.

## License

MIT
