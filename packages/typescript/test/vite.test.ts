/**
 * The Vite plugin copies every file the package loads by URL: a module `engine-loader.ts` can load and the plugin
 * leaves out is a 404 in a Vite build (the Draco and KTX2 modules were, until 2.38.0)
 */
import { expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

const root = join(import.meta.dir, '..');

test('the Vite plugin copies every file the package loads by URL', () => {
  const loader = readFileSync(join(root, 'src/engine-loader.ts'), 'utf8');
  const plugin = readFileSync(join(root, 'vite.js'), 'utf8');
  const type = /export type AssetFile =([^;]*);/.exec(loader)?.[1] ?? '';
  const loaded = new Set([...type.matchAll(/'([\w.]+)'/g)].map((m) => m[1]));
  const files = /const FILES = \[([^\]]*)\]/.exec(plugin)?.[1] ?? '';
  const copied = new Set([...files.matchAll(/'([\w.]+)'/g)].map((m) => m[1]));

  expect(loaded.size).toBeGreaterThan(8);
  expect([...loaded].filter((file) => !copied.has(file))).toEqual([]);
});

test('the package exports every file the worker or a page may be given the URL of', () => {
  const { exports } = JSON.parse(readFileSync(join(root, 'package.json'), 'utf8')) as { exports: object };
  const plugin = readFileSync(join(root, 'vite.js'), 'utf8');
  const files = /const FILES = \[([^\]]*)\]/.exec(plugin)?.[1] ?? '';
  const copied = [...files.matchAll(/'([\w.]+)'/g)].map((m) => m[1] ?? '');

  expect(copied.filter((file) => !Object.hasOwn(exports, `./${file}`))).toEqual([]);
});
