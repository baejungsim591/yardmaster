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

Which kind of Pages project this is has not been checked yet. In the Cloudflare
dashboard, open Workers & Pages, the project, then Settings > Build.

- If it shows a Git repository, build command, and branch control, it uses Git
  integration. Each deployment in the Deployments tab shows a commit.
- If there is no Git repository and deployments show "Upload", it is a direct upload
  project. A direct upload project cannot be converted to Git integration; a new
  project is needed, and the custom domain is then moved over.

Also confirm that getyardmaster.app is listed under Custom domains.

### Recommended setup

Git integration: production branch `main`, build watch paths `site/*`, root directory
`site`, build command `pnpm build`, output `dist`, and environment variable
`PNPM_VERSION` set to the version in `site/package.json` `packageManager`, plus
`ASTRO_TELEMETRY_DISABLED=1`. Enable
previews for same-repo branches only; fork pull requests get no preview.

Direct upload: add a deploy workflow that runs `pnpm build` and then
`cloudflare/wrangler-action` (`pages deploy dist`). Use an API token limited to
Cloudflare Pages Edit, stored as a secret in a `production` GitHub environment that only
allows `main`. Add this workflow only once this option is chosen.
