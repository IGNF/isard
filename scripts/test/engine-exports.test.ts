// The names the page's engine exports to JavaScript (`js_name` in its `wasm_bindgen` attributes) are a contract with
// the SDK: moving the Rust that declares them from one file or crate to another must not add, drop or rename one.
// The list is kept in tests/fixtures/engine-exports.txt, one name a line, sorted; after a deliberate change, write it
// again with `ENGINE_EXPORTS=write bun test scripts/test/engine-exports.test.ts` and review the diff.

import { expect, test } from 'bun:test';
import { readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

const root = join(import.meta.dir, '..', '..');
const ENGINE_SOURCES = join(root, 'legacy/crates/renderers/wgpu/src');
const FIXTURE = join(root, 'tests/fixtures/engine-exports.txt');

const rustFiles = (folder: string): string[] =>
  readdirSync(folder, { withFileTypes: true }).flatMap((entry) => {
    const path = join(folder, entry.name);

    if (entry.isDirectory()) return rustFiles(path);

    return entry.name.endsWith('.rs') ? [path] : [];
  });

const exportedNames = (): string[] => {
  const names = rustFiles(ENGINE_SOURCES).flatMap((file) =>
    [...readFileSync(file, 'utf8').matchAll(/\bjs_name\s*=\s*"?([A-Za-z_$][\w$]*)"?/g)].flatMap(
      (match) => match[1] ?? [],
    ),
  );

  return [...new Set(names)].sort();
};

test('the engine exports the names the SDK calls, no more and no fewer', () => {
  const names = exportedNames();

  if (process.env.ENGINE_EXPORTS === 'write') writeFileSync(FIXTURE, `${names.join('\n')}\n`);

  expect(names).toEqual(readFileSync(FIXTURE, 'utf8').trimEnd().split('\n'));
});
