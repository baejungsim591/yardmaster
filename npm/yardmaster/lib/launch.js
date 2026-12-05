'use strict';
// Runs the prebuilt `yardmaster` / `yardmaster-mcp` binary for this machine.
//
// npm installs exactly one of the optional platform packages below (each declares `os`
// and `cpu`, Linux ones also `libc`), the pattern esbuild and Biome use. Nothing is
// downloaded at install time and there is no postinstall script.

const { spawnSync } = require('node:child_process');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');

/** `${process.platform}-${process.arch}` → the package that carries its binaries. */
const PLATFORM_PACKAGES = Object.freeze({
  'darwin-arm64': 'yardmaster-darwin-arm64',
  'darwin-x64': 'yardmaster-darwin-x64',
  'linux-arm64': 'yardmaster-linux-arm64',
  'linux-x64': 'yardmaster-linux-x64',
  'win32-x64': 'yardmaster-win32-x64',
});

const OTHER_INSTALLS =
  'Other ways to install: https://getyardmaster.app/docs (Homebrew, release archives, ' +
  '`cargo install yardmaster-cli yardmaster-mcp`).';

class LauncherError extends Error {}

/** The platform package for a platform/arch pair, or null when there is none. */
function platformPackage(platform, arch) {
  return Object.prototype.hasOwnProperty.call(PLATFORM_PACKAGES, `${platform}-${arch}`)
    ? PLATFORM_PACKAGES[`${platform}-${arch}`]
    : null;
}

/**
 * Absolute path of binary `name` for this machine.
 * Throws LauncherError with a message meant for the user when there is none.
 */
function binaryPath(name, options = {}) {
  const platform = options.platform || process.platform;
  const arch = options.arch || process.arch;
  const resolve = options.resolve || require.resolve;

  const pkg = platformPackage(platform, arch);
  if (!pkg) {
    throw new LauncherError(
      `no prebuilt binary for ${platform}-${arch}. ` +
        `Supported: ${Object.keys(PLATFORM_PACKAGES).join(', ')}. ${OTHER_INSTALLS}`,
    );
  }

  let manifest;
  try {
    manifest = resolve(`${pkg}/package.json`);
  } catch {
    const libc =
      platform === 'linux'
        ? ' The Linux binaries need glibc 2.35 or newer; musl systems such as Alpine are not supported.'
        : '';
    throw new LauncherError(
      `the package "${pkg}" with the ${platform}-${arch} binary is not installed. ` +
        'It is an optional dependency of "yardmaster": reinstall without ' +
        '--no-optional / --omit=optional, and with the same OS and CPU you run it on.' +
        `${libc} ${OTHER_INSTALLS}`,
    );
  }

  const file = platform === 'win32' ? `${name}.exe` : name;
  return path.join(path.dirname(manifest), 'bin', file);
}

/** Exit code a shell reports for a process ended by `signal` (128 + number). */
function signalExitCode(signal) {
  const number = os.constants.signals[signal];
  return typeof number === 'number' ? 128 + number : 1;
}

/**
 * Runs binary `name` with `args`, stdio inherited, and ends this process the way the
 * binary ended: the same exit code, or the same signal re-raised on this process.
 */
function run(name, args = process.argv.slice(2)) {
  let bin;
  try {
    bin = binaryPath(name);
  } catch (error) {
    if (error instanceof LauncherError) {
      process.stderr.write(`${name}: ${error.message}\n`);
      process.exit(1);
    }
    throw error;
  }

  let result = spawnSync(bin, args, { stdio: 'inherit' });
  // A package manager that dropped the executable bit (seen with some tarball
  // extractors): restore it once and retry.
  if (result.error && result.error.code === 'EACCES' && process.platform !== 'win32') {
    try {
      fs.chmodSync(bin, 0o755);
      result = spawnSync(bin, args, { stdio: 'inherit' });
    } catch {
      // Keep the first error.
    }
  }

  if (result.error) {
    process.stderr.write(`${name}: could not run ${bin}: ${result.error.message}\n`);
    process.exit(1);
  }
  if (result.signal) {
    // Forward the signal that ended the binary (Ctrl-C, a client's SIGTERM, a crash),
    // so whoever started us sees the same ending. The exit code is a fallback for a
    // signal that does not end a Node process by default.
    process.exitCode = signalExitCode(result.signal);
    process.kill(process.pid, result.signal);
    return;
  }
  process.exit(result.status === null ? 1 : result.status);
}

module.exports = { PLATFORM_PACKAGES, LauncherError, platformPackage, binaryPath, signalExitCode, run };
