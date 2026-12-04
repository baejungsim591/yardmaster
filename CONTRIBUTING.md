# Contributing

Thanks for looking. Small, focused pull requests are the easiest to review.

## Setup

- Rust stable via rustup (`rust-toolchain.toml` pins the channel and components).
- Node 22+ and pnpm 11 for the tray app.
- Tauri 2 prerequisites for your OS: <https://v2.tauri.app/start/prerequisites/>.

```bash
cd app && pnpm install && pnpm build && cd ..   # the app crate embeds app/dist
cargo build --workspace
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all
```

Try things:

```bash
cargo run -p yardmaster-cli -- list
cargo run -p yardmaster-mcp                # speaks MCP over stdio
cd app && pnpm tauri dev                # tray app with hot reload
cd app && pnpm dev                      # UI only, in a browser, with fixture data
```

## Where things live

`docs/architecture.md` is the map: one core crate that owns every fact and side effect,
and three thin clients (CLI, MCP server, tray app). Please read the *Invariants*
section before touching discovery, attribution, or kill code.

## Rules that CI enforces

- `cargo fmt`, clippy `pedantic` with warnings as errors, and tests on macOS, Linux,
  and Windows. Anything OS-specific goes behind `cfg` with a fallback.
- No `unwrap`/`expect` outside tests; `unsafe` is forbidden workspace-wide.
- Public items in `yardmaster-core` carry doc comments.
- Strict TypeScript, no `any`; the frontend never computes port facts itself.

## Rules that reviewers enforce

- **Every termination goes through `kill_safely`.** Graceful first; forcing is always
  an explicit second step in every client.
- **No new dependencies without a reason** in the PR description: what it does, its
  license (MIT/Apache/BSD), and maintenance status. No code from FSL or unlicensed
  projects.
- **No telemetry, no network calls** unless the user triggers them and they are
  documented as opt-in.
- Secrets never leave the core: only allow-listed environment variable names are read
  from other processes, and command lines are redacted before any client sees them.

## Docs and website

The website and the documentation live in `site/` (Astro with Starlight). Docs pages are
Markdown or MDX in `site/src/content/docs/docs/`; the file path is the URL, and every page
has an "Edit this page" link that opens it on GitHub. To work locally:

```bash
cd site && pnpm install && pnpm dev     # landing at /, docs at /docs/
cd site && pnpm typecheck && pnpm build
```

A pull request that touches `site/**` or `docs/**` runs the site check: typecheck, build,
and an offline link check. How to write a page, the components (`UiPath`, `Shot`,
`SafetyNote`, the App/CLI/MCP tabs), and the style rules are on the
[Contributing page of the docs](site/src/content/docs/docs/contributing.mdx) and in
`site/README.md`.

## Commits

Conventional Commits: `feat(core): …`, `fix(cli): …`, `docs: …`, `chore: …`. One
logical change per commit is ideal but not required for a PR.

## Reporting a port that is misattributed

Open an issue with the output of `yardmaster whois <port> --json` (command lines are
redacted, but skim it first) and what you expected. Detection heuristics live in
`crates/core/src/project/` and `crates/core/src/agent.rs`; tests next to them are the
best place to encode a new case.
