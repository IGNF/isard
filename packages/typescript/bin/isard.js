#!/usr/bin/env node
/**
 * `npx isard …`: runs isard's command-line tool (apps/tools, in Rust) from the binary npm installed for this machine,
 * its arguments, input and output passed through, and exits with its code. `ISARD_BINARY` gives another binary (one
 * built from a checkout: `cargo build --release -p isard-tools`).
 */
import { spawnSync } from 'node:child_process';
import { createRequire } from 'node:module';
import { constants } from 'node:os';
import { binaryPackage, binaryPath } from './platform.js';

const require = createRequire(import.meta.url);
const { platform, arch, env } = process;

const fail = (message) => {
  console.error(`isard: ${message}`);
  process.exit(1);
};

/** The binary of this machine's package, failing with what to do when there is none or npm left it out */
const installedBinary = () => {
  // The glibc version is reported by a Node built against glibc only
  const musl = platform === 'linux' && !process.report.getReport().header.glibcVersionRuntime;
  const published = Object.keys(require('../package.json').optionalDependencies ?? {});
  const path = binaryPath({ platform, arch, musl }, published);
  const instead =
    'build it from a clone of the repository (`cargo install --path apps/tools`) or give its path in ISARD_BINARY';

  if (!path) {
    return fail(`no binary in the npm package for ${platform}-${arch}${musl ? ' (musl)' : ''}: ${instead}`);
  }

  try {
    return require.resolve(path);
  } catch {
    return fail(
      `${binaryPackage(platform, arch)} is not installed: its optional dependencies were left out ` +
        '(`--omit=optional`, `--no-optional`, or a lockfile made on another platform). Install isard again with ' +
        `them, or ${instead}`,
    );
  }
};

const result = spawnSync(env.ISARD_BINARY || installedBinary(), process.argv.slice(2), { stdio: 'inherit' });

if (result.error) fail(result.error.message);

// A binary killed by a signal has no status: the shell's convention, 128 + the signal's number
process.exitCode = result.signal ? 128 + (constants.signals[result.signal] ?? 0) : result.status;
