# Releasing

Everything below is driven by `.github/workflows/release.yml`; the maintainer's manual
part is bumping versions, tagging, and publishing the draft.

## 1. Bump and tag

```bash
scripts/bump-version.sh 0.2.0        # Cargo.toml, app crate, tauri.conf.json, package.json
# update CHANGELOG.md: move Unreleased into a 0.2.0 section with today's date
git commit -am "chore: release v0.2.0"
git tag v0.2.0
git push && git push --tags
```

The workflow builds:

| Job | Output |
|---|---|
| `cli` × 5 targets | `yardmaster-vX.Y.Z-<target>.tar.gz` (`.zip` on Windows) with `yardmaster`, `yardmaster-mcp`, LICENSE, README, plus a `.sha256` |
| `app` × 3 OSes | macOS universal `.dmg` + `.app.tar.gz`, Windows `.exe` (NSIS, per-user; WiX rejects pre-release tags), Linux `.deb` + `.AppImage` |
| `publish` | attaches the CLI archives and rendered `yardmaster.rb` / `yardmaster-app.rb` to the same draft release |

Everything lands on a **draft** GitHub Release named after the tag. Review the assets,
paste the changelog section into the body, then publish. A tag containing `-` (e.g.
`v0.2.0-beta.1`) is marked pre-release.

## 2. macOS signing and notarization (optional, recommended before launch)

Unsigned builds work but Gatekeeper shows "unidentified developer"; users must
right-click → Open. To sign and notarize, add these repository secrets. The workflow
skips signing when they are absent.

| Secret | Value |
|---|---|
| `APPLE_CERTIFICATE` | base64 of the `Developer ID Application` `.p12` (`base64 -i cert.p12 \| pbcopy`) |
| `APPLE_CERTIFICATE_PASSWORD` | the `.p12` password |
| `APPLE_SIGNING_IDENTITY` | `Developer ID Application: Name (TEAMID)` |
| `APPLE_ID` | Apple ID email used for notarization |
| `APPLE_PASSWORD` | an app-specific password for that Apple ID |
| `APPLE_TEAM_ID` | ten-character team id |

Without these secrets `tauri.conf.json` signs the bundle ad-hoc (`signingIdentity:
"-"`, hardened runtime, `Entitlements.plist`), which is what `scripts/install-local.sh`
installs. An ad-hoc signature is identified by its code hash, so every build is a new
app to macOS privacy controls: the Desktop / Documents / Downloads prompts come back
after each install, and grants for an older build stay listed in System Settings →
Privacy & Security → Files and Folders. A Developer ID signature keeps the grants
across updates. To retest the prompts from scratch, reset only Yardmaster's grants:
`tccutil reset All dev.yardmaster.app` (the bundle id is `identifier` in
`tauri.conf.json`). Check a bundle with `codesign --verify --strict --verbose=2
Yardmaster.app` and `codesign -dv Yardmaster.app` (expect `Identifier=dev.yardmaster.app`,
`Info.plist entries=…`, `Sealed Resources version=2`). Note: GitHub sets an absent
secret to an empty string and the Tauri CLI lets a set `APPLE_SIGNING_IDENTITY`
override the config, so check the first unsigned release run's signing step.

Requirements: an Apple Developer Program membership and a Developer ID Application
certificate created in Xcode or the developer portal. Tauri handles hardened runtime,
the notarization upload, and stapling. Windows Authenticode signing is not wired up;
SmartScreen warnings are expected until it is.

## 3. Homebrew

The tap lives in a separate repository, `bartan34/homebrew-tap`, with
`Formula/yardmaster.rb` (CLI + MCP server) and `Casks/yardmaster-app.rb` (tray app).

After publishing a release:

1. Download `yardmaster.rb` from the release assets into the tap's `Formula/`. Its
   checksums were filled in by the workflow.
2. Download `yardmaster-app.rb`, compute `shasum -a 256 Yardmaster_X.Y.Z_universal.dmg`, put it
   in the `sha256` line, and copy into `Casks/`.
3. Commit and push the tap. Users then run:

```bash
brew tap bartan34/tap
brew install yardmaster             # CLI + MCP server
brew install --cask yardmaster-app  # tray app
```

Once the project is renamed, update the class/cask names in `packaging/homebrew/`.

## 4. Other install paths

- `cargo install --git https://github.com/bartan34/yardmaster yardmaster-cli yardmaster-mcp`
  works today; crates.io publishing waits for the final name.
- Linux: the `.deb` installs to `/usr/bin/yardmaster-app`; the AppImage is self-contained.
  A tray icon requires an AppIndicator-capable desktop (GNOME needs the AppIndicator
  extension).
- Windows: the NSIS installer is per-user and needs no admin rights.

## 5. Recording the README GIF

`docs/demo.gif` is recorded from the real UI with fixture data, so it needs no screen
recording and shows no one's machine:

1. `pnpm --dir app dev` (the UI in a browser on :1420 with the mock backend).
2. In another terminal: `pnpm --dir site demo-gif`. It drives headless Chrome through
   ⌘1…⌘6 (Now, Reclaim, History, Usage, Config with its MCP list, Hygiene after a
   scan), 1120×720, dark, and writes `docs/demo.gif` (about 250 KB). `SCHEME=light`
   records the light theme; `CHROME=…` points at another Chrome binary.
3. Look at the frames before committing; re-record after a visible UI change.

The README embeds it as `![Yardmaster demo](docs/demo.gif)`. A screen recording of the
tray popover (QuickTime or `cmd+shift+5`, then `gifski --fps 15 --width 800`) is still
the way to show the popover itself.

## 6. Checklist before the first public release

- [ ] Final project name chosen; rename crates, binary, identifier `dev.yardmaster.app`,
      Homebrew templates, `repository` URLs.
- [ ] LICENSE holder name spelled as intended.
- [ ] `CHANGELOG.md` has a dated section.
- [ ] Apple secrets configured (or accept the Gatekeeper warning for v0.x).
- [ ] Tap repository created.
- [ ] README GIF recorded.

## Website

The site lives in `site/` (Astro with Starlight for `/docs`, the landing as a React
island, Tailwind; pnpm version from `packageManager`, Node from `site/.node-version`). It is published on Cloudflare Pages at
https://getyardmaster.app with root directory `site`, build command `pnpm build`, and
output directory `dist`.

### Checks on pull requests

`.github/workflows/site-check.yml` runs on pull requests and pushes to `main` that touch
`site/**`, `docs/**`, or the workflow itself. It installs with a frozen lockfile, runs
`pnpm typecheck` and `pnpm build`, then checks internal links offline with lychee
against `site/dist` (broken links fail the run). Once a week, and on manual dispatch, it
also checks external links. It uses no secrets and has read-only permissions, so it is
safe for fork pull requests. Ignored hosts (localhost, example domains) are listed in
`site/lychee.toml`. It does not deploy.

`.github/dependabot.yml` opens weekly grouped updates for GitHub Actions, `site/` and
`app/` npm dependencies, and Cargo.

### How the site deploys

Cloudflare Pages with Git integration: Cloudflare watches `bartan34/yardmaster`, builds
`site/` on every push to `main` that touches it, and publishes to getyardmaster.app.
Nothing about the deploy lives in GitHub: no workflow, no Cloudflare token in the
repository, so a pull request (from a fork or not) can never reach a deploy credential.
Pull requests get the secret-free `site-check.yml` above.

The old project was a Direct Upload project (no Git repository under Settings > Build),
which cannot be converted, so the site moves to a new project once:

1. Workers & Pages > Create > Pages > Connect to Git. Install the Cloudflare GitHub app
   for `bartan34/yardmaster` only (not "All repositories") and pick the repository.
2. Build settings: framework preset None, root directory `site`, build command
   `pnpm build`, output directory `dist`, production branch `main`.
3. Environment variables (Production and Preview): `PNPM_VERSION` = the version in
   `site/package.json` `packageManager` (11.10.0 today), `NODE_VERSION` = `site/.node-version`
   (22), and `ASTRO_TELEMETRY_DISABLED` = `1`.
4. Save and deploy, then open the `*.pages.dev` URL and check the landing and `/docs/`.
5. Settings > Build > Build watch paths: include `site/*`, so README or Rust changes do
   not trigger a build. Branch control: production `main`; preview branches "All
   non-production branches" (Pages builds branches of this repository only, never
   forks; choose "None" to turn previews off).
6. Move the domain: in the old project, Custom domains > remove getyardmaster.app; in the
   new one, Custom domains > add getyardmaster.app (when the domain's DNS is on Cloudflare the
   record is updated for you; otherwise point the CNAME at the new `*.pages.dev` name).
   Expect a few minutes while the certificate is issued.
7. Once the domain serves from the new project, delete the old Direct Upload project.

When `PNPM_VERSION` or `.node-version` changes, update the two variables in step 3.

### Who can deploy and release

- **The live site** changes only on a push to `main`, so only people who can write to
  `main` can deploy it. Fork pull requests are never built by Cloudflare and never see a
  credential; they get `site-check.yml` only.
- **Preview URLs** (`*.pages.dev`) are built for branches of this repository, so only
  people with write access create them. They never change getyardmaster.app.
- **App and CLI releases** start from a `v*` tag, so only people who can push tags
  release.
- **The Cloudflare account** can deploy and roll back from the dashboard: keep its
  members to the maintainer.

Before anyone else gets write access, add GitHub rulesets (Settings > Rules > Rulesets):

1. Branch `main`: require a pull request, block force pushes, restrict deletions, and keep
   the bypass list to the maintainer.
2. Tags `v*`: restrict creation, updates, and deletion to the maintainer (bypass list).

And keep Settings > Actions > General > "Require approval for all outside collaborators"
on, so a fork's workflow runs only after the maintainer approves it.
