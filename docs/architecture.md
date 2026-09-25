# Architecture

Status: week 1. This document grows as modules land.

## Principles

1. **One core, thin clients.** `portkit-core` owns all facts and all side effects. The
   CLI, MCP server, and Tauri app format and present; they do not compute.
2. **Cheap polling.** Discovery reads OS socket tables directly (`listeners` crate) and
   refreshes only the PIDs that own sockets (`sysinfo` with `ProcessesToUpdate::Some`).
   Target: a 2-second poll loop with negligible idle CPU.
3. **Safe by construction.** Termination has exactly one code path with protected
   processes, graceful-then-forceful escalation, and verification that the port is
   actually free afterwards.
4. **Cross-platform first.** Everything must build and pass tests on macOS, Linux, and
   Windows in CI.

## Crate: `portkit-core`

| Module | Responsibility | Status |
|---|---|---|
| `model` | `Snapshot`, `PortEntry`, `Protocol`, `BindScope`. Serde wire format shared by all clients. | done |
| `discovery` | `Discovery` engine: enumerate sockets, merge dual-stack binds, enrich with process info (cwd, cmdline, exe, parent, CPU, memory). | done |
| `error` | `Error` / `Result`. | done |
| `project` | Walk `cwd` ancestors for manifests (package.json, Cargo.toml, go.mod, pyproject.toml, Gemfile, composer.json, .git) → project name, framework, git branch/worktree. | week 2 |
| `agent` | Attribute a process to an AI coding agent (Claude Code, Cursor, Codex) via its environment / ancestry; detect orphans. | week 2 |
| `kill` | `kill_safely`: protected list → SIGTERM → wait → verify → optional SIGKILL; process-tree termination. | week 2 |
| `config` | User config (protected list, pins, labels, hidden ports) in the OS config dir. | week 4 |

### Data flow

```
OS socket tables ──listeners──▶ raw Listener set
                                   │ filter TCP LISTEN (+ UDP on request), drop port 0
                                   │ group by (port, protocol, pid), merge bind addrs
                                   ▼
                     sysinfo refresh for exactly those PIDs
                                   ▼
                          Snapshot { entries: Vec<PortEntry> }
                                   │
              ┌────────────────────┼─────────────────────┐
              ▼                    ▼                     ▼
        CLI table / JSON      MCP tool results      Tauri events → React
```

### Known platform notes

- **macOS**: unprivileged users see only their own processes' sockets. Root-owned or
  other users' listeners are missing; a privileged helper is a v1.x item.
- **macOS**: when a process rewrites its own `argv` (Next.js shows as `next-server (v14.2.3)`),
  `sysinfo` reads past the real arguments and `cmdline` contains environment variables.
  Week 2 must sanitise this (stop at the first `KEY=value`-shaped argument after argv[0])
  and must never print raw environments in CLI/JSON output, since they can hold secrets.
- **Linux**: same restriction via `/proc`; `listeners` uses procfs.
- **Windows**: `listeners` uses `GetExtendedTcpTable`; some ports reserved by Hyper-V
  appear "in use" with no owning process (`netsh int ipv4 show excludedportrange`).
  Surface this as a hint in week 5.

## Crate: `portkit-cli`

`portkit list [--json] [--udp]`. Table rendering via `comfy-table`. Week 2 adds
`whois <port>`, `kill <port>`, `free-port`.

## Planned: `portkit-mcp` (week 5)

stdio MCP server exposing `list_ports`, `whois`, `get_free_port`, `kill_port`. Reuses
`portkit-core` types verbatim as tool result JSON.

## Planned: `app/` (week 3)

Tauri 2. Rust side runs a `Discovery` loop, diffs snapshots, and emits only changes.
React renders the list; all actions call Tauri commands that delegate to core.
