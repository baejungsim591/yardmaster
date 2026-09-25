# Architecture

Status: week 2 complete (core discovery, project detection, agent attribution, safe
kill, CLI). This document grows as modules land.

## Principles

1. **One core, thin clients.** `portkit-core` owns all facts and all side effects. The
   CLI, MCP server, and Tauri app format and present; they do not compute.
2. **Cheap polling.** Discovery reads OS socket tables directly (`listeners` crate) and
   refreshes only the PIDs that own sockets plus their ancestors (`sysinfo` with
   `ProcessesToUpdate::Some`). No subprocess is spawned per poll. Target: a 2-second
   poll loop with negligible idle CPU.
3. **Safe by construction.** Termination has exactly one code path
   (`kill::kill_safely`) with refusal rules, identity checks, graceful-then-forceful
   escalation, and verification that the port is actually free afterwards.
4. **Secrets never leave the core.** Only an allowlist of environment variable names is
   read from other processes; command lines are redacted before they reach any client.
5. **Cross-platform first.** Everything must build and pass tests on macOS, Linux, and
   Windows in CI. OS-specific code sits behind `cfg` with a documented fallback.

## Crate: `portkit-core`

| Module | Responsibility | Status |
|---|---|---|
| `model` | `Snapshot`, `PortEntry`, `Protocol`, `BindScope`. Serde wire format shared by all clients. | done |
| `discovery` | `Discovery` engine: enumerate sockets, merge dual-stack binds, build the process table, run project/agent/classification enrichment, redact. | done |
| `process` | `ProcessTable`: facts for listener PIDs and their ancestors (bounded), allowlisted env markers, macOS argv/env overrun sanitiser. | done |
| `project` | `infer()`: bounded manifest walk, monorepo `repo/package` naming, `git` (file-based branch/worktree) and `framework` (cmdline basename rules, dependency tables) submodules. | done |
| `agent` | Attribution to Claude Code / Codex / Cursor / … via env markers merged up the launcher chain and ancestor signatures; session liveness; orphan reasons. | done |
| `classify` | `Category` (Dev/Database/Docker/Editor/System/Other) with hidden-by-default, helper-port, and protected-by-default flags. | done |
| `kill` | `kill_safely`: refuse → identify → tree snapshot → graceful → backoff wait → verify → optional force. `taskkill` on Windows. Supervisor hints. | done |
| `redact` | Secret masking (`KEY=…`, `--flag=…`, URL credentials, bearer tokens) and control-character stripping. | done |
| `free_port` | First free TCP port in a range, checked against the snapshot and a real bind. | done |
| `error` | `Error` / `Result`. | done |
| `config` | User config (protected list, pins, labels, hidden ports) in the OS config dir. | week 4 |

### Data flow

```
OS socket tables ──listeners──▶ raw Listener set
                                   │ filter TCP LISTEN (+ UDP), drop port 0
                                   │ group by (port, protocol, pid), merge bind addrs
                                   ▼
             ProcessTable::collect(listener pids → ancestors, ≤ 24 hops)
                                   │ + ensure(session pids named by markers)
                                   ▼
     per entry: project::infer ─▶ agent::attribute ─▶ classify ─▶ orphan_reason
                                   ▼
                          Snapshot { entries: Vec<PortEntry> }   (cmdline redacted)
                                   │
              ┌────────────────────┼─────────────────────┐
              ▼                    ▼                     ▼
        CLI table / JSON      MCP tool results      Tauri events → React
```

### Invariants

- Every termination goes through `kill::kill_safely`. It refuses PID ≤ 1, our own
  process, other users' processes, and the protected list (unless `allow_protected`),
  re-checks name and start time so a recycled PID is never signalled, and reports
  `PermissionDenied` rather than erroring.
- `process::MARKER_KEYS` is the only set of environment variables ever read from other
  processes. Marker *values* are used for attribution and then dropped; the wire format
  carries only agent name, confidence, evidence, and an 8-character session id.
- `PortEntry.cmdline` is always the redacted form.
- `agent::orphan_reason` never treats "parent is PID 1" alone as an orphan: agent-started
  servers routinely daemonise (Astro 7 does it deliberately). The `LauncherGone` hint
  additionally requires a recognised dev runtime and no known owner, and is informational.

### Heuristics worth knowing

- **Project name**: walk up from cwd at most 8 levels, stopping at `/` and below `$HOME`.
  Per directory, check every manifest (package.json, Cargo.toml, go.mod, pyproject.toml,
  composer.json, Gemfile, mix.exs, requirements.txt, pom.xml, build.gradle, *.csproj);
  when several exist, the process runtime breaks the tie (a Tauri app is `package.json`
  for `node` and `Cargo.toml` for `cargo`). Keep walking to find a workspace root
  (pnpm-workspace.yaml, `workspaces` in package.json, `[workspace]`, go.work, lerna,
  nx, turbo) and name packages `repo/package`. Throwaway cwds (`/`, `$HOME`, `/tmp`,
  `~/Library`, `/Applications`, …) fall back to the executable's directory, then the
  parent process's cwd.
- **Framework**: match argv tokens by *basename* only (`vite`, `next`, `manage.py
  runserver`), including the parent's argv because `next-server` rewrites its own; then
  dependency tables per manifest kind; major version from the dependency string or a
  `(v14.2.3)` title suffix.
- **Git**: `.git` may be a file. `gitdir:` pointing into `…/worktrees/<name>` is a
  linked worktree; `…/modules/<name>` is a submodule. `HEAD` is read from the linked
  gitdir, not the main one. A missing gitdir means the worktree was pruned.
- **Agent markers**: `CLAUDECODE=1` + `CLAUDE_CODE_SESSION_ID` + `CLAUDE_PID`,
  `CODEX_THREAD_ID`, `CURSOR_AGENT`, `GEMINI_CLI`, `TERM_PROGRAM=vscode` (fork resolved
  via `VSCODE_GIT_ASKPASS_*`), and others in `process::MARKER_KEYS`. Markers are merged
  from the listener up to 10 ancestors (nearest wins) and never read through `tmux`,
  `screen`, `zellij`, `sshd`, or init. Session liveness = the session PID exists *and*
  still matches the agent's signature.

### Known platform notes

- **macOS**: unprivileged users see only their own processes' sockets. Root-owned or
  other users' listeners are missing; a privileged helper is a v1.x item. When a
  process rewrites its own `argv` (`next-server (v14.2.3)`), `sysinfo` reads past the
  real arguments into the environment block; `process::sanitize_cmdline` cuts the
  trailing `UPPER_CASE=value` run. Apple-signed platform binaries expose no environment.
- **Linux**: same restriction via `/proc`; `listeners` uses procfs; environments come
  from `/proc/<pid>/environ` for own-user processes.
- **Windows**: `listeners` uses `GetExtendedTcpTable`; environments are read from the
  PEB by `sysinfo` and are unavailable for elevated processes. Ports reserved by Hyper-V
  appear "in use" with no owning process (`netsh int ipv4 show excludedportrange`).
  Kill uses `taskkill /PID <pid> /T` then `/F`; "Access is denied" maps to
  `PermissionDenied`.

## Crate: `portkit-cli`

```
portkit [--json] list [--all] [--udp]
portkit [--json] whois <port>
portkit [--json] kill <port> [--grace N] [--no-force] [--no-tree] [--allow-protected]
portkit [--json] free-port [--from N] [--to N]
```

`list` hides `hidden_by_default` rows (system daemons, editors, other users) unless
`--all`; orphans are never hidden. `kill` exits 1 when the port is not free afterwards.

## Planned: `portkit-mcp` (week 5)

stdio MCP server exposing `list_ports`, `whois`, `get_free_port`, `kill_port`. Reuses
`portkit-core` types verbatim as tool result JSON. Agents get the strict path: protected
and agent-owned targets are refused rather than warned.

## Planned: `app/` (week 3)

Tauri 2. Rust side runs a `Discovery` loop (2 s visible / 10 s hidden, adaptive backoff),
diffs snapshots keyed by `(pid, port, protocol)`, and emits only changes. React renders
the list; all actions call Tauri commands that delegate to core. Tray icon with the dev
port count, WebView popover under the icon, `ActivationPolicy::Accessory` on macOS.
