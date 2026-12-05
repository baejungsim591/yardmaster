// Tests for the npm launcher and the package builder. Run: node --test npm/test/
// Uses fake platform packages and fake binaries (shell scripts) in a temporary folder;
// no registry, no network, no real Yardmaster binary.

import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import fs from 'node:fs';
import { createRequire } from 'node:module';
import os from 'node:os';
import path from 'node:path';
import { after, describe, test } from 'node:test';
import { fileURLToPath } from 'node:url';

const require = createRequire(import.meta.url);
const npmDir = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const launch = require('../yardmaster/lib/launch.js');

const scratch = fs.mkdtempSync(path.join(os.tmpdir(), 'yardmaster-npm-test-'));
after(() => fs.rmSync(scratch, { recursive: true, force: true }));

const unix = process.platform !== 'win32';
const hostPkg = launch.platformPackage(process.platform, process.arch);

const FAKE_BINARY = `#!/bin/sh
if [ "$1" = "--signal" ]; then kill -TERM $$; fi
echo "$(basename "$0") args:$*"
exit "\${YM_FAKE_EXIT:-0}"
`;

/** node_modules with copies of the npm/ sources and a fake platform package for this host. */
function fakeInstall(name, { withPlatform = true } = {}) {
  const root = path.join(scratch, name);
  const nm = path.join(root, 'node_modules');
  fs.cpSync(path.join(npmDir, 'yardmaster'), path.join(nm, 'yardmaster'), { recursive: true });
  fs.cpSync(path.join(npmDir, 'yardmaster-mcp'), path.join(nm, 'yardmaster-mcp'), { recursive: true });
  if (withPlatform) {
    const pkgDir = path.join(nm, hostPkg);
    fs.mkdirSync(path.join(pkgDir, 'bin'), { recursive: true });
    fs.writeFileSync(path.join(pkgDir, 'package.json'), JSON.stringify({ name: hostPkg, version: '0.0.0' }));
    for (const bin of ['yardmaster', 'yardmaster-mcp']) {
      fs.writeFileSync(path.join(pkgDir, 'bin', bin), FAKE_BINARY, { mode: 0o755 });
    }
  }
  return nm;
}

function runNode(script, args, env = {}) {
  return spawnSync(process.execPath, [script, ...args], {
    encoding: 'utf8',
    env: { ...process.env, ...env },
  });
}

describe('binaryPath', () => {
  test('maps every supported platform to its package and binary name', () => {
    const resolve = (id) => `/nm/${id}`;
    assert.equal(
      launch.binaryPath('yardmaster', { platform: 'darwin', arch: 'arm64', resolve }),
      path.join('/nm/yardmaster-darwin-arm64', 'bin', 'yardmaster'),
    );
    assert.equal(
      launch.binaryPath('yardmaster-mcp', { platform: 'linux', arch: 'x64', resolve }),
      path.join('/nm/yardmaster-linux-x64', 'bin', 'yardmaster-mcp'),
    );
    assert.equal(
      launch.binaryPath('yardmaster', { platform: 'win32', arch: 'x64', resolve }),
      path.join('/nm/yardmaster-win32-x64', 'bin', 'yardmaster.exe'),
    );
    assert.deepEqual(Object.keys(launch.PLATFORM_PACKAGES).sort(), [
      'darwin-arm64',
      'darwin-x64',
      'linux-arm64',
      'linux-x64',
      'win32-x64',
    ]);
  });

  test('unsupported platform: a clear error naming what is supported', () => {
    for (const [platform, arch] of [['freebsd', 'x64'], ['win32', 'arm64'], ['linux', 'ia32'], ['linux', 'constructor']]) {
      assert.throws(
        () => launch.binaryPath('yardmaster', { platform, arch, resolve: () => assert.fail('must not resolve') }),
        (error) =>
          error instanceof launch.LauncherError &&
          error.message.includes(`no prebuilt binary for ${platform}-${arch}`) &&
          error.message.includes('darwin-arm64, darwin-x64, linux-arm64, linux-x64, win32-x64'),
      );
    }
  });

  test('platform package missing: says it is optional, and mentions glibc on Linux', () => {
    const missing = () => {
      throw Object.assign(new Error('Cannot find module'), { code: 'MODULE_NOT_FOUND' });
    };
    assert.throws(
      () => launch.binaryPath('yardmaster', { platform: 'linux', arch: 'x64', resolve: missing }),
      (error) =>
        error instanceof launch.LauncherError &&
        error.message.includes('"yardmaster-linux-x64"') &&
        error.message.includes('--omit=optional') &&
        error.message.includes('glibc'),
    );
    assert.throws(
      () => launch.binaryPath('yardmaster', { platform: 'darwin', arch: 'x64', resolve: missing }),
      (error) => error instanceof launch.LauncherError && !error.message.includes('glibc'),
    );
  });

  test('signal exit codes follow the shell convention', () => {
    if (unix) {
      assert.equal(launch.signalExitCode('SIGINT'), 130);
      assert.equal(launch.signalExitCode('SIGTERM'), 143);
    }
    assert.equal(launch.signalExitCode('SIGNOPE'), 1);
  });
});

describe('launcher end to end', { skip: !unix || !hostPkg ? 'needs a supported Unix host' : false }, () => {
  test('forwards arguments and the exit code', () => {
    const nm = fakeInstall('args');
    const result = runNode(path.join(nm, 'yardmaster/bin/yardmaster.js'), ['list', '--json', 'two words'], {
      YM_FAKE_EXIT: '7',
    });
    assert.equal(result.status, 7, result.stderr);
    assert.equal(result.stdout.trim(), 'yardmaster args:list --json two words');
  });

  test('exit code 0 stays 0', () => {
    const nm = fakeInstall('zero');
    const result = runNode(path.join(nm, 'yardmaster/bin/yardmaster.js'), ['--version']);
    assert.equal(result.status, 0, result.stderr);
  });

  test('re-raises the signal that ended the binary', () => {
    const nm = fakeInstall('signal');
    const result = runNode(path.join(nm, 'yardmaster/bin/yardmaster.js'), ['--signal']);
    assert.equal(result.signal, 'SIGTERM');
    assert.equal(result.status, null);
  });

  test('restores a dropped executable bit', () => {
    const nm = fakeInstall('chmod');
    fs.chmodSync(path.join(nm, hostPkg, 'bin', 'yardmaster'), 0o644);
    const result = runNode(path.join(nm, 'yardmaster/bin/yardmaster.js'), ['ok']);
    assert.equal(result.status, 0, result.stderr);
    assert.equal(result.stdout.trim(), 'yardmaster args:ok');
  });

  test('yardmaster-mcp from both packages runs the MCP binary', () => {
    const nm = fakeInstall('mcp');
    for (const script of ['yardmaster/bin/yardmaster-mcp.js', 'yardmaster-mcp/bin/yardmaster-mcp.js']) {
      const result = runNode(path.join(nm, script), ['--version']);
      assert.equal(result.status, 0, result.stderr);
      assert.equal(result.stdout.trim(), 'yardmaster-mcp args:--version');
    }
  });

  test('missing platform package: exit 1 with the reason', () => {
    const nm = fakeInstall('missing', { withPlatform: false });
    const result = runNode(path.join(nm, 'yardmaster/bin/yardmaster.js'), ['list']);
    assert.equal(result.status, 1);
    assert.match(result.stderr, new RegExp(`yardmaster: the package "${hostPkg}"`));
    assert.equal(result.stdout, '');
  });
});

const haveTools = unix && ['tar', 'zip', 'unzip'].every((tool) => spawnSync('which', [tool]).status === 0);

describe('build-packages', { skip: haveTools ? false : 'needs tar, zip, and unzip' }, () => {
  const builder = path.join(npmDir, 'scripts/build-packages.mjs');

  function fakeArchives(version) {
    const dir = path.join(scratch, `archives-${version}`);
    fs.mkdirSync(dir, { recursive: true });
    const targets = [
      'aarch64-apple-darwin',
      'x86_64-apple-darwin',
      'aarch64-unknown-linux-gnu',
      'x86_64-unknown-linux-gnu',
      'x86_64-pc-windows-msvc',
    ];
    for (const target of targets) {
      const name = `yardmaster-v${version}-${target}`;
      const stage = path.join(dir, name);
      fs.mkdirSync(stage);
      const windows = target.includes('windows');
      for (const bin of ['yardmaster', 'yardmaster-mcp']) {
        fs.writeFileSync(path.join(stage, windows ? `${bin}.exe` : bin), `${bin} for ${target}\n`, { mode: 0o755 });
      }
      let archive;
      if (windows) {
        // Like the release's Compress-Archive: files at the zip's root.
        archive = `${name}.zip`;
        execFileSync('zip', ['-qj', path.join(dir, archive), ...fs.readdirSync(stage).map((f) => path.join(stage, f))]);
      } else {
        // Like the release's tar: one top-level folder.
        archive = `${name}.tar.gz`;
        execFileSync('tar', ['-czf', path.join(dir, archive), '-C', dir, name]);
      }
      fs.rmSync(stage, { recursive: true });
      const hash = createHash('sha256').update(fs.readFileSync(path.join(dir, archive))).digest('hex');
      fs.writeFileSync(path.join(dir, `${archive}.sha256`), `${hash}  ${archive}\n`);
    }
    return dir;
  }

  test('builds seven packages stamped with the version, in publish order', () => {
    const version = '1.2.3-rc.1';
    const archives = fakeArchives(version);
    const out = path.join(scratch, 'out-ok');
    const result = runNode(builder, ['--version', version, '--archives', archives, '--out', out]);
    assert.equal(result.status, 0, result.stderr);

    const order = fs.readFileSync(path.join(out, 'publish-order.txt'), 'utf8').trim().split('\n');
    assert.deepEqual(order, [
      'yardmaster-darwin-arm64',
      'yardmaster-darwin-x64',
      'yardmaster-linux-arm64',
      'yardmaster-linux-x64',
      'yardmaster-win32-x64',
      'yardmaster',
      'yardmaster-mcp',
    ]);

    for (const pkg of order) {
      const manifest = JSON.parse(fs.readFileSync(path.join(out, pkg, 'package.json'), 'utf8'));
      assert.equal(manifest.name, pkg);
      assert.equal(manifest.version, version);
      assert.equal(manifest.license, 'MIT');
      assert.ok(fs.existsSync(path.join(out, pkg, 'LICENSE')), `${pkg} has LICENSE`);
      assert.ok(fs.existsSync(path.join(out, pkg, 'README.md')), `${pkg} has README.md`);
    }

    const linux = JSON.parse(fs.readFileSync(path.join(out, 'yardmaster-linux-x64/package.json'), 'utf8'));
    assert.deepEqual([linux.os, linux.cpu, linux.libc], [['linux'], ['x64'], ['glibc']]);
    assert.match(fs.readFileSync(path.join(out, 'yardmaster-linux-x64/README.md'), 'utf8'), /glibc 2\.35/);
    const mac = JSON.parse(fs.readFileSync(path.join(out, 'yardmaster-darwin-arm64/package.json'), 'utf8'));
    assert.deepEqual([mac.os, mac.cpu, mac.libc], [['darwin'], ['arm64'], undefined]);

    const binary = path.join(out, 'yardmaster-linux-arm64/bin/yardmaster-mcp');
    assert.equal(fs.readFileSync(binary, 'utf8'), 'yardmaster-mcp for aarch64-unknown-linux-gnu\n');
    assert.equal(fs.statSync(binary).mode & 0o777, 0o755);
    assert.ok(fs.existsSync(path.join(out, 'yardmaster-win32-x64/bin/yardmaster.exe')));

    const main = JSON.parse(fs.readFileSync(path.join(out, 'yardmaster/package.json'), 'utf8'));
    assert.deepEqual(Object.values(main.optionalDependencies), Array(5).fill(version));
    assert.deepEqual(Object.keys(main.optionalDependencies).sort(), order.slice(0, 5).sort());
    const mcp = JSON.parse(fs.readFileSync(path.join(out, 'yardmaster-mcp/package.json'), 'utf8'));
    assert.deepEqual(mcp.dependencies, { yardmaster: version });
  });

  test('refuses an archive whose checksum does not match', () => {
    const version = '1.2.4';
    const archives = fakeArchives(version);
    fs.writeFileSync(path.join(archives, `yardmaster-v${version}-x86_64-apple-darwin.tar.gz.sha256`), `${'0'.repeat(64)}  x\n`);
    const result = runNode(builder, ['--version', version, '--archives', archives, '--out', path.join(scratch, 'out-bad')]);
    assert.equal(result.status, 1);
    assert.match(result.stderr, /checksum mismatch/);
  });

  test('refuses a version that is not semver', () => {
    const result = runNode(builder, ['--version', 'main', '--archives', scratch, '--out', path.join(scratch, 'out-v')]);
    assert.equal(result.status, 1);
    assert.match(result.stderr, /not a semver version: main/);
  });
});
