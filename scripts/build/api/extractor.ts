/**
 * wasm-facade's extractor, of the version of its npm package: installed once by cargo in `target/wasm-facade/<version>`
 * (`cargo install wasm-facade --version <version> --locked`), then run with the arguments wasm-facade gives it. One
 * version for both halves, the package.json's; nothing to install by hand, here or in CI
 */

import { spawnSync } from 'node:child_process';
import { existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';

const root = join(import.meta.dir, '../../..');
const { version } = JSON.parse(readFileSync(join(root, 'node_modules/wasm-facade/package.json'), 'utf8')) as {
  version: string;
};
const installed = join(root, 'target/wasm-facade', version);
const binary = join(installed, 'bin/wasm-facade');

if (!existsSync(binary)) {
  const install = spawnSync(
    'cargo',
    ['install', 'wasm-facade', '--version', `=${version}`, '--locked', '--quiet', '--root', installed],
    { stdio: 'inherit' },
  );

  if (install.status !== 0) process.exit(install.status ?? 1);
}

const run = spawnSync(binary, process.argv.slice(2), { stdio: 'inherit' });

process.exit(run.status ?? 1);
