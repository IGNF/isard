/** The crates of the bill of materials: those compiled into what ships, not those that only run in the compiler */
import { expect, test } from 'bun:test';
import { join } from 'node:path';
import { shippedCrates } from './shipped-crates.ts';

test("the engine's crates are listed without the procedural macros nor what only they depend on", async () => {
  const crates = await shippedCrates(
    join(import.meta.dir, '../..'),
    'isard-bindings-engine',
    'wasm32-unknown-unknown',
  );
  const names = crates.map(({ name }) => name);

  expect(names).toContain('isard-bindings-engine');
  expect(names).toContain('wgpu');
  expect(names).toContain('wasm-bindgen');
  expect(names).not.toContain('wasm-bindgen-macro');
  expect(names).not.toContain('wasm-bindgen-macro-support');
  expect(names).not.toContain('syn');
  expect(names).not.toContain('quote');
  expect(crates.find(({ name }) => name === 'wgpu')?.license).toBe('MIT OR Apache-2.0');
});
