#!/usr/bin/env bash
# Set the same version everywhere a release needs it, then review with `git diff`.
#   scripts/bump-version.sh 0.2.0
#
# Changes: [workspace.package] version and the exact pins on the workspace crates in
# Cargo.toml (crates.io needs them), the app crate, tauri.conf.json, app/package.json,
# and Cargo.lock. The npm packages in npm/ keep version 0.0.0 in git: the release
# workflow stamps the tag's version into them when it builds them
# (npm/scripts/build-packages.mjs), so they cannot drift.
# Uses perl rather than `sed -i`, whose flags differ between macOS and GNU.
set -euo pipefail

version="${1:?usage: scripts/bump-version.sh X.Y.Z}"
if ! [[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.]+)?$ ]]; then
  echo "not a semver version: $version" >&2
  exit 1
fi

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"
export V="$version"

# Workspace crates inherit [workspace.package].version: the first `version = ` line in
# the file. The path dependencies on each other carry `version = "=X"`.
perl -0pi -e 's/^version = "[^"]*"/version = "$ENV{V}"/m or die "no version line in Cargo.toml\n"' Cargo.toml
perl -pi -e 's/^(yardmaster-[a-z]+ = \{ path = "[^"]+", version = ")=[^"]*(" \})/$1=$ENV{V}$2/' Cargo.toml
# The app crate has its own version (Tauri reads it from tauri.conf.json too).
perl -0pi -e 's/^version = "[^"]*"/version = "$ENV{V}"/m or die "no version line in app/src-tauri/Cargo.toml\n"' app/src-tauri/Cargo.toml
# The first "version" key in each JSON file is the top-level one.
for f in app/src-tauri/tauri.conf.json app/package.json; do
  perl -0pi -e 's/"version": "[^"]*"/"version": "$ENV{V}"/ or die "no version in $ARGV\n"' "$f"
done

# Every file must now agree; stop before touching Cargo.lock if one does not.
pins="$(grep -cE "^yardmaster-[a-z]+ = \{ path = \"[^\"]+\", version = \"=$version\" \}" Cargo.toml || true)"
if [ "$pins" != "4" ]; then
  echo "expected 4 workspace pins at =$version in Cargo.toml, found $pins" >&2
  exit 1
fi

cargo update --workspace --offline >/dev/null 2>&1 || cargo update --workspace >/dev/null
echo "bumped to $version; now: git commit -am \"chore: release v$version\" && git tag v$version && git push && git push origin v$version"
