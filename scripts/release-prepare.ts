/**
 * Prepares a release of the three packages at once, to be pushed as a pull request: isard at the version given (its
 * package, the crates' `[workspace.package]`, the QGIS plugin), `isard-react-native` and `isard-map` (Python) a minor
 * version up each (both carry isard's version: their page's script and widget are made again for it), the changelog's
 * `[Unreleased]` made the version's section, then `release:dry`. Merged into main, the Release workflow publishes the
 * three (npm, PyPI).
 *
 *   bun run release:prepare 1.15.0
 */
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { $ } from 'bun';

const root = join(import.meta.dir, '..');
const version = process.argv[2] ?? '';

$.cwd(root);

if (!/^\d+\.\d+\.\d+$/.test(version)) {
  console.error('the version of isard to release: bun run release:prepare 1.15.0');
  process.exit(1);
}

/** A file's text with `pattern` replaced, failing if it is not there (a file whose shape changed) */
const replace = (path: string, pattern: RegExp, by: (match: string, ...groups: string[]) => string) => {
  const file = join(root, path);
  const text = readFileSync(file, 'utf8');

  if (!pattern.test(text)) throw new Error(`${path}: no ${pattern}`);
  writeFileSync(file, text.replace(pattern, by));
};

/** A minor version up: 0.3.0 → 0.4.0 */
const minorUp = (current: string) => {
  const [major = '0', minor = '0'] = current.split('.');

  return `${major}.${Number(minor) + 1}.0`;
};

/** The version a file states, by its pattern */
const versionIn = (path: string, pattern: RegExp): string => {
  const found = pattern.exec(readFileSync(join(root, path), 'utf8'))?.[1];

  if (!found) throw new Error(`${path}: no version`);

  return found;
};

const isard = versionIn('packages/isard/package.json', /"version": "([^"]+)"/);
const native = versionIn('packages/react-native/package.json', /"version": "([^"]+)"/);
const python = versionIn('packages/python/pyproject.toml', /^version = "([^"]+)"/m);

const nativeNext = minorUp(native);
const pythonNext = minorUp(python);

// isard: its package, the crates, the QGIS plugin
replace('packages/isard/package.json', /"version": "[^"]+"/, () => `"version": "${version}"`);
replace('Cargo.toml', /(\[workspace\.package\][^[]*?^version = )"[^"]+"/ms, (_, head) => `${head}"${version}"`);
replace('integrations/qgis/isard_viewer/metadata.txt', /^version=.*$/m, () => `version=${version}`);
// The React Native package and the Python one, a minor version up
replace('packages/react-native/package.json', /"version": "[^"]+"/, () => `"version": "${nativeNext}"`);
replace('packages/python/pyproject.toml', /^version = "[^"]+"/m, () => `version = "${pythonNext}"`);
replace('packages/python/src/isard_map/__init__.py', /__version__ = "[^"]+"/, () => `__version__ = "${pythonNext}"`);
// The changelog's unreleased changes, the version's section
const today = new Date().toISOString().slice(0, 10);

replace(
  'CHANGELOG.md',
  /^## \[Unreleased\]\n/m,
  () =>
    `## [Unreleased]\n\n## [${version}] - ${today}\n\nWith \`isard-react-native\` ${nativeNext} and \`isard-map\` ${pythonNext} (Python).\n`,
);

// The lockfiles, the build (isard's declarations: React Native's method names), the page's script and the widget
// made for this isard, the Python reference (it states the package's version)
await $`cargo update -w -q`;
await $`bun install`.quiet();
await $`bun run build`.quiet();
await $`bun run build`.cwd(join(root, 'packages/react-native')).quiet();
await $`bun packages/python/scripts/build-widget.ts`;
await $`uv lock -q`.cwd(join(root, 'packages/python'));
await $`uv run -q python scripts/reference.py`.cwd(join(root, 'packages/python'));
await $`bun run release:dry`;

console.log(
  `isard ${isard} → ${version}, isard-react-native ${native} → ${nativeNext}, isard-map ${python} → ${pythonNext}: ` +
    'complete the changelog section if needed, push a pull request; merged, the Release workflow publishes the three',
);
