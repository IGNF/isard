/**
 * isard's command line on npm, the way Biome ships its own: the Rust tool (apps/tools) built by the Release workflow
 * for each platform below (its `binaries` job), each binary published as its own package `isard-cli-<os>-<cpu>` at
 * isard's version, whose `os`, `cpu` and `libc` fields let npm install it on that platform only. `isard` lists them as
 * optional dependencies at its version, added when it is packed (in the repository they would send `bun install`
 * after versions not published yet), and its `bin/isard.js` runs the one npm installed: `npx isard assets …`.
 */
import { chmodSync, copyFileSync, mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { binaryPackage } from '../../packages/typescript/bin/platform.js';

/** The platforms a binary is built for, by Node's names (`process.platform`, `process.arch`); Linux's against glibc */
export const CLI_PLATFORMS = [
  { os: 'darwin', cpu: 'arm64' },
  { os: 'darwin', cpu: 'x64' },
  { os: 'linux', cpu: 'x64' },
  { os: 'linux', cpu: 'arm64' },
  { os: 'win32', cpu: 'x64' },
] as const;

export interface CliPackage {
  name: string;
  os: string;
  cpu: string;
  /** The binary's file in the package */
  binary: string;
}

export const cliPackages = (): CliPackage[] =>
  CLI_PLATFORMS.map(({ os, cpu }) => ({
    name: binaryPackage(os, cpu),
    os,
    cpu,
    binary: os === 'win32' ? 'isard.exe' : 'isard',
  }));

/** A platform package's manifest at a version: isard's licence and repository (npm's provenance checks the latter) */
export const cliManifest = (cli: CliPackage, isard: Record<string, unknown>, version: string) => ({
  name: cli.name,
  version,
  description: `The binary of isard's command line for ${cli.os}-${cli.cpu}, run by the package isard (\`npx isard\`)`,
  license: isard.license,
  author: isard.author,
  homepage: isard.homepage,
  repository: isard.repository,
  bugs: isard.bugs,
  os: [cli.os],
  cpu: [cli.cpu],
  ...(cli.os === 'linux' ? { libc: ['glibc'] } : {}),
  files: [cli.binary],
  publishConfig: { access: 'public' },
});

/** isard's optional dependencies: every platform package, at isard's version */
export const cliDependencies = (version: string) =>
  Object.fromEntries(cliPackages().map(({ name }) => [name, version]));

/**
 * A platform package laid out in `dir` for npm, emptied first: its manifest, the licence, and the binary made
 * executable (a workflow's artifacts lose the mode; npm's archive keeps it). Without a binary, the placeholder that
 * is a package's first version.
 */
export const layOutCliPackage = (
  dir: string,
  cli: CliPackage,
  manifest: ReturnType<typeof cliManifest>,
  licence: string,
  binary?: string,
) => {
  rmSync(dir, { recursive: true, force: true });
  mkdirSync(dir, { recursive: true });
  writeFileSync(join(dir, 'package.json'), `${JSON.stringify(manifest, null, 2)}\n`);
  copyFileSync(licence, join(dir, 'LICENSE'));
  if (binary) {
    copyFileSync(binary, join(dir, cli.binary));
    chmodSync(join(dir, cli.binary), 0o755);
  }
};
