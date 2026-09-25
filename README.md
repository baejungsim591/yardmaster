# portkit (placeholder name)

> See, name, and safely stop everything running on your local ports — and let your AI
> coding agents do the same without fighting over port 3000.

**Status: pre-alpha.** Cross-platform CLI works. Tray app, MCP server, and project
detection are in progress.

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
cargo run -p portkit-cli -- list
cargo run -p portkit-cli -- list --json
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
