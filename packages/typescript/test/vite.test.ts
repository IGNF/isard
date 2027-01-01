/**
 * The Vite plugin copies every file the package loads by URL, and the package exports them: one left out is a 404 in a
 * Vite build. Read from the package built (`dist/`)
 */
import { expect, test } from 'bun:test';
import { existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import isard from '../vite.js';

const root = join(import.meta.dir, '..');

const loader = readFileSync(join(root, 'src/engine-loader.ts'), 'utf8');
/** The files `engine-loader.ts` loads by URL */
const loaded = [...loader.matchAll(/\(\) => new URL\('\.\/([\w.]+)', import\.meta\.url\)/g)].map((m) => m[1] ?? '');

test('the Vite plugin copies every file the package loads by URL', () => {
  const copied: string[] = [];
  const plugin = isard({ folder: 'assets' }) as unknown as { generateBundle: () => void };

  plugin.generateBundle.call({ emitFile: ({ fileName }: { fileName: string }) => copied.push(fileName) });

  expect(loaded.length).toBeGreaterThan(8);
  expect(copied.sort()).toEqual(loaded.map((file) => `assets/${file}`).sort());
});

test('the package exports every file the worker or a page may be given the URL of', () => {
  const missing = loaded.filter((file) => !existsSync(Bun.resolveSync(`isard/${file}`, root)));

  expect(missing).toEqual([]);
});
