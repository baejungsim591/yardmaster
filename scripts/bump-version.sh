#!/usr/bin/env bash
# Set the same version everywhere a release needs it, then review with `git diff`.
#   scripts/bump-version.sh 0.2.0
set -euo pipefail

version="${1:?usage: scripts/bump-version.sh X.Y.Z}"
if ! [[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.]+)?$ ]]; then
  echo "not a semver version: $version" >&2
  exit 1
fi

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

# Workspace crates inherit from [workspace.package].
sed -i.bak -E "0,/^version = \".*\"/s//version = \"$version\"/" Cargo.toml
# The app crate has its own version (Tauri reads it from tauri.conf.json too).
sed -i.bak -E "0,/^version = \".*\"/s//version = \"$version\"/" app/src-tauri/Cargo.toml
sed -i.bak -E "s/\"version\": \".*\"/\"version\": \"$version\"/" app/src-tauri/tauri.conf.json app/package.json
find . -name "*.bak" -not -path "./node_modules/*" -not -path "./target/*" -delete

cargo update --workspace --offline >/dev/null 2>&1 || cargo update --workspace >/dev/null
echo "bumped to $version; now: git commit -am \"chore: release v$version\" && git tag v$version && git push --tags"
