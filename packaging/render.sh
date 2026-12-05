#!/usr/bin/env bash
# Render the package-manager files for one release.
#
#   packaging/render.sh <version> <out-dir>
#
# Checksums come from the environment, each a 64-character lowercase sha256:
#   SHA_MAC_ARM SHA_MAC_INTEL SHA_LINUX_ARM SHA_LINUX_INTEL   CLI archives (Homebrew formula)
#   SHA_WIN_X64                                               Windows CLI zip (Scoop)
#   SHA_DMG                                                   Yardmaster-macOS-universal.dmg (cask)
#   SHA_SETUP_EXE                                             Yardmaster-Windows-x64-setup.exe (winget)
# RELEASE_DATE (YYYY-MM-DD) defaults to today in UTC.
#
# Writes <out-dir>/yardmaster.rb, yardmaster-app.rb, yardmaster.json, and
# winget/BarisTanriverdi.Yardmaster*.yaml, and fails if any placeholder is left.
set -euo pipefail

version="${1:?usage: packaging/render.sh <version> <out-dir>}"
out="${2:?usage: packaging/render.sh <version> <out-dir>}"
if ! [[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.]+)?$ ]]; then
  echo "render.sh: not a semver version: $version" >&2
  exit 1
fi

release_date="${RELEASE_DATE:-$(date -u +%F)}"
if ! [[ "$release_date" =~ ^[0-9]{4}-[0-9]{2}-[0-9]{2}$ ]]; then
  echo "render.sh: RELEASE_DATE must be YYYY-MM-DD, got: $release_date" >&2
  exit 1
fi

for var in SHA_MAC_ARM SHA_MAC_INTEL SHA_LINUX_ARM SHA_LINUX_INTEL SHA_WIN_X64 SHA_DMG SHA_SETUP_EXE; do
  value="${!var:-}"
  if ! [[ "$value" =~ ^[0-9a-f]{64}$ ]]; then
    echo "render.sh: $var must be a lowercase sha256, got: '${value}'" >&2
    exit 1
  fi
done

here="$(cd "$(dirname "$0")" && pwd)"
mkdir -p "$out/winget"

render() {
  sed -e "s/__VERSION__/$version/g" \
      -e "s/__RELEASE_DATE__/$release_date/g" \
      -e "s/__SHA_MAC_ARM__/$SHA_MAC_ARM/g" \
      -e "s/__SHA_MAC_INTEL__/$SHA_MAC_INTEL/g" \
      -e "s/__SHA_LINUX_ARM__/$SHA_LINUX_ARM/g" \
      -e "s/__SHA_LINUX_INTEL__/$SHA_LINUX_INTEL/g" \
      -e "s/__SHA_WIN_X64__/$SHA_WIN_X64/g" \
      -e "s/__SHA_DMG__/$SHA_DMG/g" \
      -e "s/__SHA_SETUP_EXE__/$SHA_SETUP_EXE/g" \
      "$1" > "$2"
}

render "$here/homebrew/yardmaster.rb.tmpl" "$out/yardmaster.rb"
render "$here/homebrew/yardmaster-app.rb.tmpl" "$out/yardmaster-app.rb"
render "$here/scoop/yardmaster.json.tmpl" "$out/yardmaster.json"
for tmpl in "$here"/winget/*.yaml.tmpl; do
  name="$(basename "$tmpl" .tmpl)"
  render "$tmpl" "$out/winget/$name"
done

if grep -rnE '__[A-Z_]+__' "$out/yardmaster.rb" "$out/yardmaster-app.rb" "$out/yardmaster.json" "$out/winget"; then
  echo "render.sh: placeholders left (above)" >&2
  exit 1
fi
echo "rendered $version into $out"
