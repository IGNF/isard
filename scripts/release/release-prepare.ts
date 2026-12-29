/**
 * Prepares a release of the two packages at once, to be pushed as a pull request, both at the version given: isard
 * (its package, the crates' `[workspace.package]`, the QGIS plugin) and `isard-map` (Python), which carries isard (its
 * widget is made again for it), so that one number says which go together; the changelog's `[Unreleased]` made the
 * version's section, then `release:dry`. Merged into main, the Release workflow publishes both (npm, PyPI).
 *
 *   bun run release:prepare 2.1.0
 */
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { $ } from 'bun';
import { withVersionSection } from './version-section.ts';

const root = join(import.meta.dir, '../..');
const version = process.argv[2] ?? '';

$.cwd(root);

if (!/^\d+\.\d+\.\d+$/.test(version)) {
  console.error('the version to release: bun run release:prepare 2.1.0');
  process.exit(1);
}

/** A file's text with `pattern` replaced, failing if it is not there (a file whose shape changed) */
const replace = (path: string, pattern: RegExp, by: (match: string, ...groups: string[]) => string) => {
  const file = join(root, path);
  const text = readFileSync(file, 'utf8');

  if (!pattern.test(text)) throw new Error(`${path}: no ${pattern}`);
  writeFileSync(file, text.replace(pattern, by));
};

/** The version a file states, by its pattern */
const versionIn = (path: string, pattern: RegExp): string => {
  const found = pattern.exec(readFileSync(join(root, path), 'utf8'))?.[1];

  if (!found) throw new Error(`${path}: no version`);

  return found;
};

const isard = versionIn('packages/typescript/package.json', /"version": "([^"]+)"/);
const python = versionIn('packages/python/pyproject.toml', /^version = "([^"]+)"/m);

// isard: its package, the crates, the QGIS plugin
replace('packages/typescript/package.json', /"version": "[^"]+"/, () => `"version": "${version}"`);
replace('Cargo.toml', /(\[workspace\.package\][^[]*?^version = )"[^"]+"/ms, (_, head) => `${head}"${version}"`);
replace('integrations/qgis/isard_viewer/metadata.txt', /^version=.*$/m, () => `version=${version}`);
// The Python package, at the same version
replace('packages/python/pyproject.toml', /^version = "[^"]+"/m, () => `version = "${version}"`);
replace('packages/python/src/isard_map/__init__.py', /__version__ = "[^"]+"/, () => `__version__ = "${version}"`);
// The changelog's unreleased changes, the version's section
const today = new Date().toISOString().slice(0, 10);
const changelogPath = join(root, 'CHANGELOG.md');
const changelog = readFileSync(changelogPath, 'utf8');
const prepared = withVersionSection(changelog, version, today);

if (prepared === changelog) {
  console.log(`CHANGELOG.md has its section ${version} already: left as it is, what [Unreleased] holds too`);
}
writeFileSync(changelogPath, prepared);

// The lockfiles, the build, the widget made for this isard, the Python reference (it states the package's version)
await $`cargo update -w -q`;
await $`bun install`.quiet();
await $`bun run build`.quiet();
await $`bun packages/python/scripts/build-widget.ts`;
await $`uv lock -q`.cwd(join(root, 'packages/python'));
await $`uv run -q python scripts/reference.py`.cwd(join(root, 'packages/python'));
await $`bun run release:dry`;

console.log(
  `isard ${isard}, isard-map ${python} → ${version}: ` +
    'complete the changelog section if needed, push a pull request; merged, the Release workflow publishes both',
);
