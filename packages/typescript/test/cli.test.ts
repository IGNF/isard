/**
 * `npx isard`: the launcher finds the binary of the machine's platform package and runs it, or says why it cannot
 */
import { describe, expect, setDefaultTimeout, test } from 'bun:test';
import { spawnSync } from 'node:child_process';
import { chmodSync, cpSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { binaryPackage, binaryPath } from '../bin/platform.js';

// Each test starts node: on a machine busy building, that alone can take more than bun's 5 s
setDefaultTimeout(30_000);

const published = ['isard-cli-darwin-arm64', 'isard-cli-linux-x64', 'isard-cli-win32-x64'];

test('a platform’s binary: its package named after Node’s platform and architecture', () => {
  expect(binaryPackage('darwin', 'arm64')).toBe('isard-cli-darwin-arm64');
  expect(binaryPath({ platform: 'darwin', arch: 'arm64', musl: false }, published)).toBe(
    'isard-cli-darwin-arm64/isard',
  );
  expect(binaryPath({ platform: 'win32', arch: 'x64', musl: false }, published)).toBe('isard-cli-win32-x64/isard.exe');
});

test('no binary for a platform isard publishes none for, nor for Linux with musl', () => {
  expect(binaryPath({ platform: 'freebsd', arch: 'x64', musl: false }, published)).toBeUndefined();
  expect(binaryPath({ platform: 'linux', arch: 'x64', musl: true }, published)).toBeUndefined();
});

// A fake installation: isard's launcher in node_modules, the machine's platform package with a script as binary
describe.skipIf(process.platform === 'win32')('the launcher', () => {
  const name = binaryPackage(process.platform, process.arch);

  const install = (withBinary: boolean) => {
    const modules = join(mkdtempSync(join(tmpdir(), 'isard-launcher-')), 'node_modules');
    const isard = join(modules, 'isard');
    const manifest = JSON.parse(readFileSync(join(import.meta.dir, '../package.json'), 'utf8'));

    cpSync(join(import.meta.dir, '../bin'), join(isard, 'bin'), { recursive: true });
    writeFileSync(
      join(isard, 'package.json'),
      JSON.stringify({ ...manifest, optionalDependencies: { [name]: '0.0.0' } }),
    );
    if (withBinary) {
      mkdirSync(join(modules, name));
      writeFileSync(join(modules, name, 'isard'), '#!/bin/sh\necho "ran with $*"\nexit 3\n');
      chmodSync(join(modules, name, 'isard'), 0o755);
    }

    return join(isard, 'bin/isard.js');
  };

  const run = (launcher: string, env: Record<string, string> = {}) =>
    spawnSync('node', [launcher, 'assets', '--help'], { encoding: 'utf8', env: { ...process.env, ...env } });

  test('runs the installed binary with the arguments and exits with its code', () => {
    const { stdout, status } = run(install(true));

    expect(stdout).toBe('ran with assets --help\n');
    expect(status).toBe(3);
  });

  test('says the optional dependency was left out when the package is not installed', () => {
    const { stderr, status } = run(install(false));

    expect(stderr).toContain(`${name} is not installed: its optional dependencies were left out`);
    expect(stderr).toContain('ISARD_BINARY');
    expect(status).toBe(1);
  });

  test('ISARD_BINARY runs another binary', () => {
    const launcher = install(false);
    const binary = join(launcher, '../../../other');

    writeFileSync(binary, '#!/bin/sh\necho "other with $*"\n');
    chmodSync(binary, 0o755);

    const { stdout, status } = run(launcher, { ISARD_BINARY: binary });

    expect(stdout).toBe('other with assets --help\n');
    expect(status).toBe(0);
  });
});
