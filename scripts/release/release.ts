/**
 * Releases the packages on npm: `isard`, and `isard-react-native` at the same version. Raising a package's
 * version (for isard: packages/typescript/package.json and the crates' `[workspace.package]`, a changelog section) and
 * pushing it to main is its release. Once the checks pass on main, the Release workflow runs `--publish`: each package
 * whose version is not on npm yet is built and published with provenance through npm's trusted publishing (no token
 * anywhere), isard first (isard-react-native's page loads it); isard's commit is then tagged `v<version>` with a GitHub
 * release of its changelog section and its bill of materials (`scripts/build/sbom.ts`, CycloneDX). On a machine, `bun run release:dry` checks a release before pushing it (isard's
 * version described in the changelog, the same in the crates; build, lint, types, tests) and packs each new version
 * without publishing: its file list. A package npm does not have yet is left to `--first` (isard-react-native's first
 * version, published from a machine logged in to npm: npm's trusted publishing is set up in a package's settings, after
 * it exists).
 */
import { copyFileSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { $ } from 'bun';

const root = join(import.meta.dir, '../..');
const publish = process.argv.includes('--publish');
$.cwd(root);

const fail = (message: string): never => {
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
const native = packageAt('packages/react-native');

const onNpm = async (name: string, version: string) =>
  (await $`npm view ${name}@${version} version`.nothrow().quiet().text()).trim() === version;

/** Whether npm has the package at all: a package's first version is published by hand, npm's trusted publishing being
 * set up in its settings after it */
const known = async (name: string) => (await $`npm view ${name} name`.nothrow().quiet().text()).trim() === name;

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

const isardNew = !(await onNpm(isard.manifest.name, version));
const nativeKnown = await known(native.manifest.name);
const nativeNew = nativeKnown && !(await onNpm(native.manifest.name, native.manifest.version));

if (!nativeKnown && !process.argv.includes('--first')) {
  console.log(
    `${native.manifest.name} is not on npm yet: publish its first version by hand (\`bun scripts/release/release.ts --first\`, logged in with \`npm login\`), then add the Release workflow as its trusted publisher on npmjs.com`,
  );
}

/** What npm has of the versions here: isard's, isard-react-native's (or that it waits for its first one) */
const onNpmAlready = () =>
  `isard@${version} is on npm, ${native.manifest.name}@${native.manifest.version} ${nativeKnown ? 'too' : 'waits for its first version'}`;

/** isard as npm takes it: the repository's README, changelog and licence beside it */
const prepareIsard = () => {
  ['README.md', 'CHANGELOG.md', 'LICENSE'].forEach((file) => {
    copyFileSync(join(root, file), join(isard.dir, file));
  });
};

/** isard-react-native as npm takes it: its page's script made by the sources (checked), the licence beside it, its
 * manifest without what only the repository uses (its scripts, its `workspace:` development dependencies) */
const prepareNative = async () => {
  await $`bun run check`.cwd(native.dir);
  copyFileSync(join(root, 'LICENSE'), join(native.dir, 'LICENSE'));

  const { devDependencies: _dev, scripts: _scripts, ...published } = native.manifest;

  writeFileSync(native.path, `${JSON.stringify(published, null, 2)}\n`);
};

// npm ≥ 11.5: trusted publishing (OpenID Connect from the workflow), provenance attached from a public repository
// (npm refuses it from a private one)
const npmPublish = (dir: string) =>
  $`npx --yes npm@11 publish --access public --provenance=${process.env.PROVENANCE !== 'false'}`.cwd(dir);

if (process.argv.includes('--first')) {
  // On a machine, logged in to npm: the first version of isard-react-native, as the workflow will publish the next ones
  if (nativeKnown) fail(`${native.manifest.name} is on npm already: the Release workflow publishes its versions`);

  const kept = readFileSync(native.path, 'utf8');

  await prepareNative();

  // In the terminal: npm asks there for the one-time password, or waits while it is given in the browser
  const { exitCode } = Bun.spawnSync(['npx', '--yes', 'npm@11', 'publish', '--access', 'public'], {
    cwd: native.dir,
    stdio: ['inherit', 'inherit', 'inherit'],
  });

  // Its manifest as the repository has it, published or not
  writeFileSync(native.path, kept);
  if (exitCode !== 0) fail(`npm publish failed (${exitCode})`);
  console.log(
    `${native.manifest.name}@${native.manifest.version} published: add the Release workflow as its trusted publisher`,
  );
  process.exit(0);
}

if (publish) {
  // In the workflow, on the commit the checks passed on
  if (!isardNew && !nativeNew) {
    console.log(`nothing new to publish: ${onNpmAlready()}`);
    process.exit(0);
  }
  await $`bun run build`;
  if (isardNew) {
    prepareIsard();
    await npmPublish(isard.dir);

    // The tag and the GitHub release, its notes the changelog section of the version
    const changelog = readFileSync(join(root, 'CHANGELOG.md'), 'utf8');
    const start = changelog.indexOf(`## [${version}]`);
    const next = changelog.indexOf('\n## [', start + 1);
    const notes = changelog.slice(changelog.indexOf('\n', start) + 1, next < 0 ? undefined : next).trim();
    const sha = process.env.RELEASE_SHA ?? (await $`git rev-parse HEAD`.text()).trim();

    await $`gh release create v${version} --target ${sha} --title ${`isard ${version}`} --notes ${notes}`;

    // Its bill of materials (CycloneDX): the crates of its WebAssembly modules, the Python package's dependencies
    const sbom = `isard-${version}.cdx.json`;

    await $`bun scripts/build/sbom.ts ${sbom}`;
    await $`gh release upload v${version} ${sbom}`;
  }
  if (nativeNew) {
    await prepareNative();
    await npmPublish(native.dir);
  }
  process.exit(0);
}

if (!isardNew && !nativeNew) fail(`nothing new to publish (${onNpmAlready()}): raise a version`);
// The build first: the types need the engine's bindings it generates
await $`bun run build`;
await $`bun run lint`;
await $`bun run typecheck`;
await $`bun run test`;
if (isardNew) {
  prepareIsard();
  await $`npx --yes npm@11 pack --dry-run`.cwd(isard.dir);
}
if (nativeNew) {
  const kept = readFileSync(native.path, 'utf8');

  await prepareNative();
  try {
    await $`npx --yes npm@11 pack --dry-run`.cwd(native.dir);
  } finally {
    // The repository's manifest back
    writeFileSync(native.path, kept);
  }
}
console.log(
  `${[isardNew && `isard@${version}`, nativeNew && `${native.manifest.name}@${native.manifest.version}`].filter(Boolean).join(' and ')} ready: push to main, the Release workflow publishes once the checks pass`,
);
