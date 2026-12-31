// A fixture made with an npm package says which version in its `reference`. A package updated without its fixture made
// again leaves the tests comparing isard with the version before: this test names the fixtures to make again.

import { expect, test } from 'bun:test';
import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { installedVersion } from './installed-version.ts';

const root = join(import.meta.dir, '../..');
/** Where the fixtures made with an npm package are */
const FOLDERS = ['tests/fixtures', 'crates/technique/graphic-engine/data'];

const { devDependencies }: { devDependencies: Record<string, string> } = JSON.parse(
  readFileSync(join(root, 'package.json'), 'utf8'),
);

/** The `reference` of a fixture, undefined for a file without one */
const referenceOf = (file: string): string | undefined => {
  const fixture: unknown = JSON.parse(readFileSync(join(root, file), 'utf8'));

  return typeof fixture === 'object' &&
    fixture !== null &&
    'reference' in fixture &&
    typeof fixture.reference === 'string'
    ? fixture.reference
    : undefined;
};

/** The packages of `package.json` a reference names, with the version it gives (`pbf 5.2.1`); a tool that is none of
 * them (GDAL, a package installed only to make the fixture) is left out */
const packagesOf = (reference: string): { name: string; version: string }[] =>
  [...reference.matchAll(/(@?[\w./-]+) (\d+\.\d+\.\d+)/g)].flatMap(([, name = '', version = '']) =>
    name in devDependencies ? [{ name, version }] : [],
  );

const made = FOLDERS.flatMap((folder) =>
  readdirSync(join(root, folder), { recursive: true, encoding: 'utf8' })
    .filter((file) => file.endsWith('.json'))
    .flatMap((file) => packagesOf(referenceOf(`${folder}/${file}`) ?? '').map((used) => ({ file, ...used }))),
);

test('the MapLibre style fixture names the package it was made with', () => {
  expect(made).toContainEqual(
    expect.objectContaining({ file: 'maplibre-style.json', name: '@maplibre/maplibre-gl-style-spec' }),
  );
});

test.each(made)('$file made with the installed $name', ({ name, version }) => {
  expect(version).toBe(installedVersion(name));
});
