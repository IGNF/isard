import { expect, test } from 'bun:test';
import type { WasmModule } from '../build/modules.ts';
import { markdownTable, unmatched, urlLines, withSection } from './wasm-modules.ts';

const noise: WasmModule = {
  name: 'isard_noise',
  folder: 'noise',
  loads: 'worker',
  when: 'with the first noise map',
  what: "a street's noise computed",
  kilobytes: 40.6,
};

test('a crate without a row is named with what to do, a row without its crate too', () => {
  expect(unmatched([noise], ['symbols'], ['noise', 'symbols'])).toEqual([]);
  expect(unmatched([], ['symbols'], ['noise', 'symbols'])).toEqual([
    'bindings/noise has no row in scripts/build/modules.ts: copy one (`MODULES`)',
  ]);
  expect(unmatched([noise], [], [])).toEqual([
    'scripts/build/modules.ts names bindings/noise, which has no Cargo.toml',
  ]);
});

test('a module fetched has its URL written out for the bundlers, an embedded one has none', () => {
  expect(urlLines([noise, { ...noise, name: 'isard_map', loads: 'embedded' }])).toBe(
    "  'isard_noise_bg.wasm': () => new URL('./isard_noise_bg.wasm', import.meta.url),\n",
  );
});

test("a row gives its line of the docs' table", () => {
  expect(markdownTable([noise])).toContain(
    "| `isard_noise_bg.wasm` | `bindings/noise` | ~41 KB | in the workers, with the first noise map | a street's noise computed |\n",
  );
});

test('a section is replaced between its two lines, and a text without them is refused', () => {
  expect(withSection('a\n// start\nold\n// end\nb', '// start', '// end', 'new\n')).toBe('a\n// start\nnew\n// end\nb');
  expect(withSection('a\n// start\nold', '// start', '// end', 'new\n')).toBeUndefined();
});
