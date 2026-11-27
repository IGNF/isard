/** The trades' rule: a cycle and an undeclared import found, the names checked against the folders, the docs' table
 * made from the table */
import { describe, expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import {
  crateDependencies,
  cratePaths,
  cycles,
  type Edge,
  isTable,
  loneSharedFiles,
  markdownTable,
  problems,
  specifiers,
  type Table,
  type Tree,
  tableErrors,
  withTable,
} from './trades.ts';

const trade = (ts: string, uses: string[] = []) => ({ about: ts, ts, rust: [], uses });
const table: Table = {
  base: { about: 'the shell', src: ['map', 'util'], test: ['shared'] },
  trades: { geodesy: trade('geodesy'), data: trade('data', ['geodesy']), cartography: trade('cartography', ['data']) },
};
const edge = (from: string, to: string): Edge => ({ from, to, file: `src/${from}/a.ts`, imported: `src/${to}/b.ts` });
const tree = (edges: Edge[], folders = ['cartography', 'data', 'geodesy', 'map']): Tree => ({
  name: 'src',
  folders,
  base: table.base.src,
  folderOf: (t) => t.ts,
  edges,
});
const exists = () => true;

describe('the graph between trades', () => {
  test('a cycle found, whatever its length; none in a tree', () => {
    expect(cycles({ a: ['b'], b: ['c'], c: ['a'], d: ['a'] })).toEqual([['a', 'b', 'c']]);
    expect(cycles({ a: ['a'] })).toEqual([['a']]);
    expect(cycles({ a: ['b', 'c'], b: ['c'], c: [] })).toEqual([]);
  });

  test('the declared imports pass', () => {
    expect(problems(table, [tree([edge('cartography', 'data'), edge('data', 'geodesy')])], exists)).toEqual([]);
  });

  test('an undeclared import fails, named by its file', () => {
    expect(problems(table, [tree([edge('geodesy', 'cartography')])], exists)).toEqual([
      'src: src/geodesy/a.ts imports src/cartography/b.ts: geodesy → cartography is not declared',
    ]);
  });

  test('a cycle of imports fails, and a cycle declared', () => {
    const cyclic: Table = { ...table, trades: { ...table.trades, geodesy: trade('geodesy', ['cartography']) } };
    const found = problems(cyclic, [tree([edge('geodesy', 'cartography'), edge('cartography', 'data')])], exists);

    expect(found).toContain('the declared uses have a cycle between cartography, data, geodesy');
    expect(problems(table, [tree([edge('data', 'geodesy'), edge('geodesy', 'data')])], exists)).toContain(
      'src: the imports have a cycle between data, geodesy',
    );
  });
});

describe('the names', () => {
  test('a folder neither a trade nor the base fails, and a trade without its folder', () => {
    expect(problems(table, [tree([], ['basemap', 'data', 'geodesy', 'map'])], exists)).toEqual([
      'src: basemap/ is neither a trade of scripts/lint/trades.json nor a folder of the base',
      'src: the trade cartography has no folder cartography/',
    ]);
  });

  test('a use of no trade fails, and a Rust place missing', () => {
    const odd: Table = {
      ...table,
      trades: { ...table.trades, data: { ...trade('data', ['nowhere']), rust: ['crates/gone'] } },
    };

    expect(problems(odd, [], (path) => path !== 'crates/gone')).toEqual([
      'data uses nowhere, which is no trade of the table',
      'data: its Rust place crates/gone does not exist',
    ]);
  });
});

test('the imports read: static, re-exported, dynamic, side-effect; not a package', () => {
  const source = [
    "import { a } from '../data/a.ts';",
    "import type { B } from './b.ts';",
    "export * from '../geodesy/crs.ts';",
    "const c = await import('../city/c.ts');",
    "import '../util/d.ts';",
    "import { e } from 'apache-arrow';",
  ].join('\n');

  expect(specifiers(source)).toEqual(['../data/a.ts', './b.ts', '../geodesy/crs.ts', '../city/c.ts', '../util/d.ts']);
});

test("the docs' table made from the table, and that of domain.md from trades.json", () => {
  const markdown = `# Title\n\n${markdownTable(table).replace(/\| \*\*data\*\*.*\n/, '')}\n\nAfter.\n`;
  const made = withTable(markdown, table) ?? '';

  expect(made).toContain('| **data** | data | `src/data/` | — | geodesy |');
  expect(made.endsWith('\n\nAfter.\n')).toBe(true);
  expect(withTable('# No markers', table)).toBeUndefined();

  const trades: unknown = JSON.parse(readFileSync(join(import.meta.dir, 'trades.json'), 'utf8'));

  if (!isTable(trades)) throw new Error(tableErrors(trades).join(', '));

  const domain = readFileSync(join(import.meta.dir, '../../docs/contribute/domain.md'), 'utf8');

  expect(withTable(domain, trades)).toBe(domain);
});

test("a Rust source's crate paths, its comments left out", () => {
  const source = [
    '//! Uses `crate::city` in its docs only',
    'use crate::view::camera::View;',
    'use crate::city::extrusion::{self, Block};',
    '    let t = crate::raster::cache::Sample::NONE; // crate::imagery',
    '/// crate::analysis',
  ].join('\n');

  expect(cratePaths(source)).toEqual(['view', 'city', 'raster']);
});

test("a crate over the core: the core's modules it imports, its comments left out", () => {
  const source = ['use isard_core::cartography::vector_tiles;', '// isard_core::city', 'use crate::ground;'].join('\n');

  expect(cratePaths(source, 'isard_core')).toEqual(['cartography']);
});

test("a crate's dependencies on the others, its tests' and benchmarks' left out", () => {
  const manifest = [
    '[dependencies]',
    'isard-core = { path = "../core" }',
    'isard-geodesy = { path = "../../../crates/domain/geodesy" }',
    'lidar = { package = "isard-lidar", path = "../lidar" }',
    'serde_json = "1"',
    '[target.\'cfg(target_arch = "wasm32")\'.dependencies]',
    'tiles3d = { package = "isard-tiles3d", path = "../tiles3d" }',
    '[dev-dependencies]',
    'isard-tools = { path = "../tools" }',
  ].join('\n');

  expect(crateDependencies(manifest)).toEqual(['core', 'geodesy', 'lidar', 'tiles3d']);
});

test('a malformed table names its faulty field', () => {
  const malformed = {
    base: { about: 'b', src: [], test: 'x' },
    trades: { city: { about: 'c', ts: 'city', rust: [] } },
  };

  expect(isTable(table)).toBe(true);
  expect(tableErrors(malformed)).toEqual(['base.test: not a list of names', 'trades.city.uses: not a list of names']);
  expect(tableErrors(42)).toEqual(['not an object']);
});

test("a shared test helper used by one folder only belongs in that folder's tests", () => {
  const tests = new Map([
    ['data/mvt.test.ts', "import { tile } from '../shared/mvt-writer.ts';"],
    ['lidar/points.test.ts', "import { tile } from '../shared/mvt-writer.ts';"],
    ['cartography/nitf.test.ts', "const f = join(import.meta.dir, '../shared/fixtures/a.ntf');"],
    ['shared/map-harness.ts', "import { fake } from './fakes.ts';"],
  ]);

  expect(loneSharedFiles(['shared/mvt-writer.ts', 'shared/fixtures/a.ntf', 'shared/fakes.ts'], tests)).toEqual([
    'packages/typescript/test/shared/fixtures/a.ntf: used by cartography only, its place is there',
    'packages/typescript/test/shared/fakes.ts: used by no test',
  ]);
});
