import { expect, test } from 'bun:test';
import { existsSync, mkdtempSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { binaryPath } from '../../packages/typescript/bin/platform.js';
import { cliDependencies, cliManifest, cliPackages, layOutCliPackage } from './cli-packages.ts';

/** The package of a platform */
const packageOf = (os: string, cpu: string) => {
  const found = cliPackages().find((cli) => cli.os === os && cli.cpu === cpu);

  if (!found) throw new Error(`no package for ${os}-${cpu}`);

  return found;
};

const isard = JSON.parse(readFileSync(join(import.meta.dir, '../../packages/typescript/package.json'), 'utf8'));

test('a package per platform, named after Node’s platform and architecture', () => {
  expect(cliPackages().map(({ name, binary }) => `${name}/${binary}`)).toEqual([
    'isard-cli-darwin-arm64/isard',
    'isard-cli-darwin-x64/isard',
    'isard-cli-linux-x64/isard',
    'isard-cli-linux-arm64/isard',
    'isard-cli-win32-x64/isard.exe',
  ]);
});

test('the launcher finds every package published, where it is installed', () => {
  const published = Object.keys(cliDependencies('2.40.0'));

  cliPackages().forEach(({ name, os, cpu, binary }) => {
    expect(binaryPath({ platform: os, arch: cpu, musl: false }, published)).toBe(`${name}/${binary}`);
  });
});

test('isard depends on every binary’s package at its own version', () => {
  expect(Object.values(cliDependencies('2.40.0'))).toEqual(Array(5).fill('2.40.0'));
});

test('a manifest npm installs on its platform only, glibc for Linux, with isard’s repository for the provenance', () => {
  const manifest = cliManifest(packageOf('linux', 'x64'), isard, '2.40.0');

  expect(manifest).toMatchObject({
    name: 'isard-cli-linux-x64',
    version: '2.40.0',
    os: ['linux'],
    cpu: ['x64'],
    libc: ['glibc'],
    files: ['isard'],
    repository: isard.repository,
  });
  expect('libc' in cliManifest(packageOf('darwin', 'arm64'), isard, '2.40.0')).toBe(false);
});

test('a package laid out: its manifest, the licence, the binary executable; the placeholder without it', () => {
  const darwin = packageOf('darwin', 'arm64');
  const work = mkdtempSync(join(tmpdir(), 'isard-cli-'));
  const binary = join(work, 'built');

  writeFileSync(binary, 'binary');
  writeFileSync(join(work, 'LICENSE'), 'MIT');
  layOutCliPackage(join(work, 'package'), darwin, cliManifest(darwin, isard, '2.40.0'), join(work, 'LICENSE'), binary);
  layOutCliPackage(join(work, 'placeholder'), darwin, cliManifest(darwin, isard, '0.0.0'), join(work, 'LICENSE'));

  expect(JSON.parse(readFileSync(join(work, 'package/package.json'), 'utf8')).name).toBe('isard-cli-darwin-arm64');
  expect(statSync(join(work, 'package/isard')).mode & 0o111).toBe(0o111);
  expect(existsSync(join(work, 'package/LICENSE'))).toBe(true);
  expect(existsSync(join(work, 'placeholder/isard'))).toBe(false);
});
