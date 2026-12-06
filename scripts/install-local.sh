#!/usr/bin/env bash
# Build Yardmaster from this checkout and install it on this Mac for everyday use
# before a release: the tray app into /Applications, the `yardmaster` CLI and the
# `yardmaster-mcp` server into ~/.cargo/bin. Run it again to update to the current
# checkout; your settings, labels, pins, and archive are kept (they live in the OS
# config and data folders, not in the app bundle).
#
#   scripts/install-local.sh            # app + CLI + MCP server
#   scripts/install-local.sh --app-only # skip the CLI and MCP server
#
# macOS only. The build is not signed with a Developer ID; because it is built on this
# Mac it carries no quarantine flag, so Gatekeeper opens it without a prompt.
set -euo pipefail

cd "$(dirname "$0")/.."
root=$(pwd)

if [[ "$(uname -s)" != Darwin ]]; then
  echo "install-local.sh: macOS only (on Linux/Windows use \`pnpm --dir app tauri build\`)." >&2
  exit 1
fi

app_only=false
for arg in "$@"; do
  case "$arg" in
    --app-only) app_only=true ;;
    -h | --help)
      sed -n '2,13p' "$0" | sed 's/^# \{0,1\}//'
      exit 0
      ;;
    *)
      echo "install-local.sh: unknown argument $arg" >&2
      exit 2
      ;;
  esac
done

target=/Applications/Yardmaster.app
bundle="$root/target/release/bundle/macos/Yardmaster.app"
commit=$(git rev-parse --short HEAD)
# Any change to tracked or untracked files means the build is not a commit.
if [[ -n "$(git status --porcelain)" ]]; then
  build="$commit+local changes"
else
  build="$commit"
fi

echo "==> Building Yardmaster ($build)"
pnpm --dir app install --frozen-lockfile
pnpm --dir app tauri build --bundles app

# The tray app, not the MCP servers agents start from the same binary with `--mcp`:
# those keep running on the old build until their agent restarts them, and waiting on
# them would never end.
tray_app_running() {
  local pid
  for pid in $(pgrep -x yardmaster-app); do
    case " $(ps -o args= -p "$pid" 2>/dev/null) " in
      *" --mcp "*) ;;
      "  ") ;; # gone since pgrep
      *) return 0 ;;
    esac
  done
  return 1
}

if tray_app_running; then
  echo "==> Quitting the running Yardmaster"
  osascript -e 'tell application id "dev.yardmaster.app" to quit' >/dev/null 2>&1 || true
  for _ in $(seq 1 20); do
    tray_app_running || break
    sleep 0.5
  done
  if tray_app_running; then
    echo "Yardmaster is still running. Quit it from its menu (right click → Quit) and run this again." >&2
    exit 1
  fi
fi
if pgrep -xq yardmaster-app; then
  echo "    (MCP servers started by agents keep the old build until the agent restarts them)"
fi

echo "==> Installing $target"
# The old bundle is replaced as a whole, so no file from a previous build lingers.
if [[ -d "$target" ]]; then
  rm -rf "$target"
fi
ditto "$bundle" "$target"

if ! $app_only; then
  echo "==> Installing yardmaster and yardmaster-mcp into ~/.cargo/bin"
  cargo install --path crates/cli --locked --quiet --force
  cargo install --path crates/mcp --locked --quiet --force
fi

# A line per install, so feedback can name the build it was seen on.
log_dir="$HOME/Library/Logs/Yardmaster"
mkdir -p "$log_dir"
printf '%s\t%s\n' "$(date '+%Y-%m-%d %H:%M')" "$build" >>"$log_dir/installed-builds.log"

echo "==> Opening Yardmaster"
open "$target"
echo "Installed build $build."
