## Summary

<!-- What changed and why. -->

Closes #

## Type

- [ ] Fix
- [ ] Feature
- [ ] Docs or website
- [ ] Refactor or CI

## Checks

- [ ] `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace` pass
- [ ] `pnpm typecheck && pnpm build` pass (app or site changes)
- [ ] Screenshots attached (UI changes)
- [ ] New dependency justified below: what it does, license (MIT/Apache/BSD), maintenance status
- [ ] Docs updated (`docs/architecture.md` for invariants, user docs for behavior)

## Safety

- [ ] Processes are stopped only through the core kill engine
- [ ] Files are removed only through the Trash mover
- [ ] Agent config changes go only through the vendor's own CLI
- [ ] No secret values in output, logs, or tests
- [ ] No new network call, unless the user triggers it and it is documented
- [ ] Test fixtures are hand-written, not copied from a real machine
