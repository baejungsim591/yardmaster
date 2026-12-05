#!/usr/bin/env node
// Builds the npm packages for one release from its CLI archives.
//
//   node npm/scripts/build-packages.mjs --version 0.2.0 --archives <dir> --out <dir>
//
// <dir> holds the release's `yardmaster-v<version>-<target>.tar.gz` / `.zip` files and
// their `.sha256` files. Every checksum is verified first. The output has one folder per
// package, every package.json stamped with <version> (the sources in npm/ keep 0.0.0),
// plus `publish-order.txt`: the five platform packages, then `yardmaster`, then
// `yardmaster-mcp`, which is the order they must reach the registry in.

import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import fs from 'node:fs';
import { createRequire } from 'node:module';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const npmDir = path.resolve(here, '..');
const repoRoot = path.resolve(npmDir, '..');
const require = createRequire(import.meta.url);
const { PLATFORM_PACKAGES } = require('../yardmaster/lib/launch.js');

/** Each platform package: the Rust target it is built from and its npm `os`/`cpu`/`libc`. */
export const PLATFORMS = [
  { pkg: 'yardmaster-darwin-arm64', target: 'aarch64-apple-darwin', os: 'darwin', cpu: 'arm64', label: 'macOS, Apple silicon' },
  { pkg: 'yardmaster-darwin-x64', target: 'x86_64-apple-darwin', os: 'darwin', cpu: 'x64', label: 'macOS, Intel' },
  { pkg: 'yardmaster-linux-arm64', target: 'aarch64-unknown-linux-gnu', os: 'linux', cpu: 'arm64', libc: 'glibc', label: 'Linux arm64 (glibc 2.35 or newer)' },
  { pkg: 'yardmaster-linux-x64', target: 'x86_64-unknown-linux-gnu', os: 'linux', cpu: 'x64', libc: 'glibc', label: 'Linux x86_64 (glibc 2.35 or newer)' },
  { pkg: 'yardmaster-win32-x64', target: 'x86_64-pc-windows-msvc', os: 'win32', cpu: 'x64', label: 'Windows x64' },
];

const BINARIES = ['yardmaster', 'yardmaster-mcp'];
const SEMVER = /^\d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?$/;

const COMMON = {
  license: 'MIT',
  author: 'Baris Tanriverdi',
  homepage: 'https://getyardmaster.app',
  bugs: { url: 'https://github.com/bartan34/yardmaster/issues' },
};

function fail(message) {
  process.stderr.write(`build-packages: ${message}\n`);
  process.exit(1);
}

function parseArgs(argv) {
  const args = {};
  for (let i = 0; i < argv.length; i += 2) {
    const key = argv[i];
    const value = argv[i + 1];
    if (!['--version', '--archives', '--out'].includes(key) || value === undefined) {
      fail('usage: build-packages.mjs --version X.Y.Z --archives <dir> --out <dir>');
    }
    args[key.slice(2)] = value;
  }
  if (!args.version || !args.archives || !args.out) {
    fail('usage: build-packages.mjs --version X.Y.Z --archives <dir> --out <dir>');
  }
  if (!SEMVER.test(args.version)) fail(`not a semver version: ${args.version}`);
  return args;
}

function sha256(file) {
  return createHash('sha256').update(fs.readFileSync(file)).digest('hex');
}

function verifyChecksum(archive) {
  const sumFile = `${archive}.sha256`;
  if (!fs.existsSync(sumFile)) fail(`missing checksum file ${sumFile}`);
  const expected = fs.readFileSync(sumFile, 'utf8').trim().split(/\s+/)[0].toLowerCase();
  const actual = sha256(archive);
  if (expected !== actual) fail(`checksum mismatch for ${archive}: expected ${expected}, got ${actual}`);
}

function findFile(dir, name) {
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) {
      const found = findFile(full, name);
      if (found) return found;
    } else if (entry.name === name) {
      return full;
    }
  }
  return null;
}

function writeJson(file, value) {
  fs.writeFileSync(file, `${JSON.stringify(value, null, 2)}\n`);
}

function copyDir(from, to) {
  fs.cpSync(from, to, { recursive: true });
}

function platformReadme(p, version) {
  const libc =
    p.libc === 'glibc'
      ? '\nBuilt for the GNU C library: it needs glibc 2.35 or newer (Ubuntu 22.04, Debian 12, ' +
        'Fedora 36, or later). musl-based systems such as Alpine are not supported.\n'
      : '';
  return `# ${p.pkg}

The ${p.label} binaries of [Yardmaster](https://getyardmaster.app) ${version}:
\`yardmaster\` (the CLI) and \`yardmaster-mcp\` (the stdio MCP server).

Do not install this package directly. Install [\`yardmaster\`](https://www.npmjs.com/package/yardmaster)
or run [\`npx -y yardmaster-mcp\`](https://www.npmjs.com/package/yardmaster-mcp); npm picks
the platform package that matches your machine.
${libc}
MIT licensed.
`;
}

function buildPlatform(p, version, archivesDir, outDir) {
  const ext = p.os === 'win32' ? 'zip' : 'tar.gz';
  const archive = path.join(archivesDir, `yardmaster-v${version}-${p.target}.${ext}`);
  if (!fs.existsSync(archive)) fail(`missing archive ${archive}`);
  verifyChecksum(archive);

  const scratch = fs.mkdtempSync(path.join(os.tmpdir(), `${p.pkg}-`));
  try {
    if (ext === 'zip') {
      execFileSync('unzip', ['-q', archive, '-d', scratch], { stdio: 'inherit' });
    } else {
      execFileSync('tar', ['-xzf', archive, '-C', scratch], { stdio: 'inherit' });
    }

    const dest = path.join(outDir, p.pkg);
    fs.mkdirSync(path.join(dest, 'bin'), { recursive: true });
    for (const name of BINARIES) {
      const file = p.os === 'win32' ? `${name}.exe` : name;
      const found = findFile(scratch, file);
      if (!found) fail(`${archive} has no ${file}`);
      const target = path.join(dest, 'bin', file);
      fs.copyFileSync(found, target);
      fs.chmodSync(target, 0o755);
    }

    const manifest = {
      name: p.pkg,
      version,
      description: `The ${p.label} binaries of Yardmaster. Install "yardmaster" instead.`,
      ...COMMON,
      repository: {
        type: 'git',
        url: 'git+https://github.com/bartan34/yardmaster.git',
        directory: 'npm',
      },
      os: [p.os],
      cpu: [p.cpu],
      ...(p.libc ? { libc: [p.libc] } : {}),
      files: ['bin'],
      preferUnplugged: true,
    };
    writeJson(path.join(dest, 'package.json'), manifest);
    fs.writeFileSync(path.join(dest, 'README.md'), platformReadme(p, version));
    fs.copyFileSync(path.join(repoRoot, 'LICENSE'), path.join(dest, 'LICENSE'));
  } finally {
    fs.rmSync(scratch, { recursive: true, force: true });
  }
}

function buildMain(version, outDir) {
  const dest = path.join(outDir, 'yardmaster');
  copyDir(path.join(npmDir, 'yardmaster'), dest);
  const manifestPath = path.join(dest, 'package.json');
  const manifest = JSON.parse(fs.readFileSync(manifestPath, 'utf8'));
  manifest.version = version;
  manifest.optionalDependencies = Object.fromEntries(PLATFORMS.map((p) => [p.pkg, version]));
  writeJson(manifestPath, manifest);
  fs.copyFileSync(path.join(repoRoot, 'LICENSE'), path.join(dest, 'LICENSE'));
}

function buildMcp(version, outDir) {
  const dest = path.join(outDir, 'yardmaster-mcp');
  copyDir(path.join(npmDir, 'yardmaster-mcp'), dest);
  const manifestPath = path.join(dest, 'package.json');
  const manifest = JSON.parse(fs.readFileSync(manifestPath, 'utf8'));
  manifest.version = version;
  manifest.dependencies = { ...manifest.dependencies, yardmaster: version };
  writeJson(manifestPath, manifest);
  fs.copyFileSync(path.join(repoRoot, 'LICENSE'), path.join(dest, 'LICENSE'));
}

function main() {
  const { version, archives, out } = parseArgs(process.argv.slice(2));

  // The launcher's table and this one must name the same packages.
  const launcherPkgs = Object.values(PLATFORM_PACKAGES).sort();
  const ourPkgs = PLATFORMS.map((p) => p.pkg).sort();
  if (JSON.stringify(launcherPkgs) !== JSON.stringify(ourPkgs)) {
    fail(`platform tables differ: launcher ${launcherPkgs} vs build ${ourPkgs}`);
  }

  const outDir = path.resolve(out);
  if (fs.existsSync(outDir) && fs.readdirSync(outDir).length > 0) fail(`${outDir} is not empty`);
  fs.mkdirSync(outDir, { recursive: true });

  const archivesDir = path.resolve(archives);
  for (const p of PLATFORMS) buildPlatform(p, version, archivesDir, outDir);
  buildMain(version, outDir);
  buildMcp(version, outDir);

  const order = [...PLATFORMS.map((p) => p.pkg), 'yardmaster', 'yardmaster-mcp'];
  fs.writeFileSync(path.join(outDir, 'publish-order.txt'), `${order.join('\n')}\n`);
  process.stdout.write(`built ${order.length} packages at ${version} in ${outDir}\n`);
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main();
}
