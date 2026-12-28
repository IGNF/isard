/**
 * Releases the packages on npm: `isard` and the binaries of its command line (`isard-cli-<os>-<cpu>`, one per
 * platform: `cli-packages.ts`), at the same version. Raising isard's version (packages/typescript/package.json and the
 * crates' `[workspace.package]`, a changelog section) and pushing it to main is its release. Once the checks pass on
 * main, the Release workflow runs `--publish`: each package whose version is not on npm yet is built and published
 * with provenance through npm's trusted publishing (no token anywhere), the binaries' packages first (isard's optional
 * dependencies), then isard; isard's commit is then tagged `v<version>` with a GitHub release of its changelog section,
 * its bill of materials (`scripts/build/sbom.ts`, CycloneDX) and the binaries. A run that failed on the way is run
 * again on the same commit: it does what is left (`release-state.ts`). On a machine, `bun run release:dry` checks a
 * release before pushing it (isard's version described in the changelog, the same in the crates; build, lint, types,
 * tests) and packs each new version without publishing: its file list (of the binaries' packages, this machine's, its
 * binary built here). A package npm does not have yet is left to `--first` (a placeholder 0.0.0 of each binary's
 * package, published from a machine logged in to npm: npm's trusted publishing is set up in a package's settings, after
 * it exists).
 */
import { copyFileSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { basename, join } from 'node:path';
import { $ } from 'bun';
import { cliDependencies, cliManifest, cliPackages, layOutCliPackage } from './cli-packages.ts';
import { binaryFile, npmView, remainingFor, stuckMessage } from './release-state.ts';

const root = join(import.meta.dir, '../..');
const publish = process.argv.includes('--publish');
$.cwd(root);

// Its type written on the name: what follows a call is then known not to run
const fail: (message: string) => never = (message) => {
  console.error(message);
  process.exit(1);
};

const isManifest = (value: unknown): value is { name: string; version: string } & Record<string, unknown> =>
  typeof value === 'object' &&
  value !== null &&
  'name' in value &&
  typeof value.name === 'string' &&
  'version' in value &&
  typeof value.version === 'string';

/** A package of the repository, its manifest read */
const packageAt = (dir: string) => {
  const path = join(root, dir, 'package.json');
  const manifest: unknown = JSON.parse(readFileSync(path, 'utf8'));

  return {
    dir: join(root, dir),
    path,
    manifest: isManifest(manifest) ? manifest : fail(`${path}: no name or version`),
  };
};

const isard = packageAt('packages/typescript');

// isard's version is described in the changelog and taken by the crates (`[workspace.package]`)
const { version } = isard.manifest;

if (!readFileSync(join(root, 'CHANGELOG.md'), 'utf8').includes(`## [${version}]`)) {
  fail(`CHANGELOG.md does not describe ${version}: add its "## [${version}] - <date>" section first`);
}

const cratesVersion = /^\[workspace\.package\][^[]*?^version = "([^"]+)"/ms.exec(
  readFileSync(join(root, 'Cargo.toml'), 'utf8'),
)?.[1];

if (cratesVersion !== version)
  fail(`the crates are at ${cratesVersion} (Cargo.toml), the package at ${version}: align them`);

const cli = cliPackages();
// Whether npm has each package at all: a package's first version is published by hand, npm's trusted publishing being
// set up in its settings after it
const cliKnown = await Promise.all(cli.map(async ({ name }) => (await npmView(name, 'name')) !== undefined));
const cliUnknown = cli.filter((_, i) => !cliKnown[i]);
const unknown = cliUnknown.map(({ name }) => name);

if (unknown.length > 0 && !process.argv.includes('--first')) {
  console.log(
    `${unknown.join(', ')} not on npm yet: publish their first versions by hand (\`bun scripts/release/release.ts --first\`, logged in with \`npm login\`), then add the Release workflow as each one's trusted publisher on npmjs.com`,
  );
}

/** Where the Release workflow puts the binaries it built, one folder per package
 * (`target/cli/isard-cli-darwin-arm64/isard`) */
const binaries = join(root, 'target/cli');
/** Where the binaries' packages are laid out for npm */
const cliDir = (name: string) => join(root, 'target/cli-packages', name);
const licence = join(root, 'LICENSE');

/** isard as npm takes it: the repository's README, changelog and licence beside it, its command line's binaries as
 * optional dependencies at its version (npm installs the one of the machine) */
const prepareIsard = () => {
  ['README.md', 'CHANGELOG.md', 'LICENSE'].forEach((file) => {
    copyFileSync(join(root, file), join(isard.dir, file));
  });
  writeFileSync(
    isard.path,
    `${JSON.stringify({ ...isard.manifest, optionalDependencies: cliDependencies(version) }, null, 2)}\n`,
  );
};

// npm ≥ 11.5: trusted publishing (OpenID Connect from the workflow), provenance attached from a public repository
// (npm refuses it from a private one)
const npmPublish = (dir: string) =>
  $`npx --yes npm@11 publish --access public --provenance=${process.env.PROVENANCE !== 'false'}`.cwd(dir);

/** Published from a machine logged in to npm, in the terminal: npm asks there for the one-time password, or waits
 * while it is given in the browser */
const publishByHand = (dir: string) =>
  Bun.spawnSync(['npx', '--yes', 'npm@11', 'publish', '--access', 'public'], {
    cwd: dir,
    stdio: ['inherit', 'inherit', 'inherit'],
  }).exitCode;

if (process.argv.includes('--first')) {
  // The first version of each package npm does not have, as the workflow will publish the next ones
  if (unknown.length === 0) fail('every package is on npm already: the Release workflow publishes their versions');
  // A binary's package: a placeholder 0.0.0 without the binary, the workflow publishing the versions that have one
  cliUnknown.forEach((pkg) => {
    layOutCliPackage(cliDir(pkg.name), pkg, cliManifest(pkg, isard.manifest, '0.0.0'), licence);

    const exitCode = publishByHand(cliDir(pkg.name));

    if (exitCode !== 0) fail(`npm publish of ${pkg.name} failed (${exitCode})`);
  });
  console.log(
    `${unknown.join(', ')} published: add the Release workflow as the trusted publisher of each on npmjs.com ` +
      '(its settings, Trusted publishing: GitHub Actions, repository IGNF/isard, workflow release.yml)',
  );
  process.exit(0);
}

/** The files of the GitHub release, by name: the bill of materials (CycloneDX) of what the version ships, and the
 * binaries, named by platform, for those who take them without npm */
const makeReleaseFiles = async (): Promise<string[]> => {
  const sbom = join(root, 'target/cli-packages', `isard-${version}.cdx.json`);

  mkdirSync(join(root, 'target/cli-packages'), { recursive: true });
  await $`bun scripts/build/sbom.ts ${sbom}`;

  return [
    sbom,
    ...cli.map((pkg) => {
      const file = join(root, 'target/cli-packages', binaryFile(pkg));

      copyFileSync(join(binaries, pkg.name, pkg.binary), file);

      return file;
    }),
  ];
};

/** The changelog's section of the version, without its heading */
const releaseNotes = (): string => {
  const changelog = readFileSync(join(root, 'CHANGELOG.md'), 'utf8');
  const start = changelog.indexOf(`## [${version}]`);
  const next = changelog.indexOf('\n## [', start + 1);

  return changelog.slice(changelog.indexOf('\n', start) + 1, next < 0 ? undefined : next).trim();
};

if (publish) {
  // In the workflow, on the commit the checks passed on
  const commit = process.env.RELEASE_SHA ?? (await $`git rev-parse HEAD`.text()).trim();
  const left = await remainingFor(isard.manifest.name, version, commit);

  if (left.step === 'nothing') {
    console.log(`nothing new to publish: isard@${version} is on npm, with its GitHub release`);
    process.exit(0);
  }
  if (left.step === 'stuck') fail(stuckMessage(version, left.commit));

  // Before anything is published: a file that cannot be made stops the release while nothing of it is out
  const files = await makeReleaseFiles();

  if (left.step === 'publish') {
    // isard's optional dependencies must be there before it, or its installation fails
    if (cliUnknown.length > 0) {
      fail(
        `${cliUnknown.map(({ name }) => name).join(', ')} not on npm: publish their first versions by hand first (\`bun scripts/release/release.ts --first\`), then add this workflow as their trusted publisher`,
      );
    }
    await $`bun run build`;
    // The binaries' packages first, each one not published yet (a release run again after a failure)
    for (const pkg of cli) {
      if (await npmView(`${pkg.name}@${version}`, 'version')) continue;
      layOutCliPackage(
        cliDir(pkg.name),
        pkg,
        cliManifest(pkg, isard.manifest, version),
        licence,
        join(binaries, pkg.name, pkg.binary),
      );
      await npmPublish(cliDir(pkg.name));
    }
    prepareIsard();
    await npmPublish(isard.dir);
  }

  // The tag and the GitHub release with its files, or those a first run did not send
  const wanted = left.step === 'finish' ? files.filter((file) => left.files.includes(basename(file))) : files;

  if (left.step === 'publish' || left.create) {
    await $`gh release create v${version} --target ${commit} --title ${`isard ${version}`} --notes ${releaseNotes()} ${wanted}`;
  } else await $`gh release upload v${version} ${wanted}`;
  process.exit(0);
}

const isardNew = !(await npmView(`${isard.manifest.name}@${version}`, 'version'));

if (!isardNew) fail(`nothing new to publish (isard@${version} is on npm): raise its version`);
// The build first: the types need the engine's bindings it generates
await $`bun run build`;
await $`bun run lint`;
await $`bun run typecheck`;
await $`bun run test`;
if (isardNew) {
  const kept = readFileSync(isard.path, 'utf8');

  prepareIsard();
  try {
    await $`npx --yes npm@11 pack --dry-run`.cwd(isard.dir);
  } finally {
    // The repository's manifest back
    writeFileSync(isard.path, kept);
  }

  // The binary's package of this machine, its binary built here
  const host = cli.find(({ os, cpu }) => os === process.platform && cpu === process.arch);

  if (host) {
    await $`cargo build --release --locked -p isard-tools`;
    layOutCliPackage(
      cliDir(host.name),
      host,
      cliManifest(host, isard.manifest, version),
      licence,
      join(root, 'target/release', host.binary),
    );
    await $`npx --yes npm@11 pack --dry-run`.cwd(cliDir(host.name));
  }
}
console.log(`isard@${version} ready: push to main, the Release workflow publishes once the checks pass`);
