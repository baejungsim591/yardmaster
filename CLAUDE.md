# CLAUDE.md

Guidance for Claude Code (and humans) working in this repository.

## What this project is

An open-source, cross-platform (macOS / Windows / Linux) tool that shows everything
listening on local ports, tells you *which project* owns each port, and lets you stop
it safely. It ships as a Rust core crate, a CLI, an MCP server for AI coding agents,
and a Tauri 2 tray app. MIT licensed, no telemetry, no accounts.

`portkit` is a **placeholder name**. Expect a rename before launch; keep the name in as
few places as possible (workspace `Cargo.toml`, crate names, CLI binary name).

`docs/architecture.md` describes the code layout and invariants and is the only
published design doc. Private planning material (market research, v1 scope, weekly
schedule) lives in `notes/`, which is git-ignored; read it for context, never publish it.

## Repository layout

```
crates/core   portkit-core  — discovery, project detection, attribution, safe kill. No UI deps.
crates/cli    portkit-cli   — `portkit` binary (clap). Thin wrapper over core.
crates/mcp    (week 5)      — stdio MCP server. Thin wrapper over core.
app/          (week 3)      — Tauri 2 + React + TypeScript tray app.
docs/         published docs (architecture). 
notes/        git-ignored private research and planning.
```

## Commands

```bash
cargo build --workspace                 # build everything
cargo test --workspace                  # unit + integration tests
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all
cargo run -p portkit-cli -- list        # try the CLI
cargo run -p portkit-cli -- list --json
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
- **Safety invariant:** every process termination goes through the single
  `kill_safely` path in `portkit-core` (protected-process list, SIGTERM → wait →
  verify → optional SIGKILL). The CLI, MCP server, and app must not bypass it.
- **No telemetry, no network calls** except features the user explicitly triggers
  (update check, tunnels) and those must be opt-in and documented.
- Keep the core crate free of Tauri, tokio-heavy, or UI dependencies.

## Code standards

Rust
- Edition 2021, stable toolchain (`rust-toolchain.toml`). `unsafe` is forbidden
  workspace-wide.
- Clippy `pedantic` is enabled as warnings and CI treats warnings as errors. Fix the
  lint; only `#[allow]` with a one-line reason when the lint is genuinely wrong.
- No `unwrap()` / `expect()` in library or binary code. Tests may use them.
- Public items in `portkit-core` need doc comments (`missing_docs` is on). Document
  `# Errors` on fallible functions.
- Errors: `thiserror` enums in `core`, `anyhow` at binary boundaries only.
- Prefer small, pure functions with unit tests over large stateful ones. Tests live in
  a `#[cfg(test)] mod tests` at the bottom of the file, integration tests in `tests/`.
- Run `cargo fmt` before declaring work done.

TypeScript / React (app, from week 3)
- Strict TypeScript, no `any`. Functional components, hooks, no class components.
- UI state is derived from snapshots sent by the Rust side; the frontend never
  computes port facts on its own.

Commits (for the maintainer): Conventional Commits, e.g. `feat(core): detect git
branch for cwd`, `fix(cli): handle empty cwd on Windows`.

## Workflow expectations

- Before implementing, read `docs/architecture.md` and the relevant module.
- Show a short plan for anything touching more than two files, then implement fully
  (no placeholders, no TODO-driven stubs).
- After changes: build, clippy, test, and run the CLI once. Report the actual output.
- Update `docs/architecture.md` when adding a module or changing an invariant.
