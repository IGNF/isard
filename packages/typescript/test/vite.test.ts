/**
 * The Vite plugin copies every file the package loads by URL: a module `engine-loader.ts` can load and the plugin
 * leaves out is a 404 in a Vite build (the Draco and KTX2 modules were, until 2.38.0)
 */
import { expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

const root = join(import.meta.dir, '..');

test('the Vite plugin copies every module the package loads', () => {
  const loader = readFileSync(join(root, 'src/engine-loader.ts'), 'utf8');
  const plugin = readFileSync(join(root, 'vite.js'), 'utf8');
  const loaded = new Set([...loader.matchAll(/'(isard_\w+_bg\.wasm)'/g)].map((m) => m[1]));
  const files = /const FILES = \[([^\]]*)\]/.exec(plugin)?.[1] ?? '';
  const copied = new Set([...files.matchAll(/'([\w.]+)'/g)].map((m) => m[1]));

  expect(loaded.size).toBeGreaterThan(8);
  expect([...loaded].filter((module) => !copied.has(module))).toEqual([]);
  expect(copied.has('decoder.worker.js') && copied.has('basemap.worker.js')).toBe(true);
});
