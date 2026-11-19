/** The trades' rule: a cycle and an undeclared import found, the names checked against the folders, the docs' table
 * made from the table */
import { describe, expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { cycles, type Edge, markdownTable, problems, specifiers, type Table, type Tree, withTable } from './trades.ts';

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
      'src: basemap/ is neither a trade of scripts/trades.json nor a folder of the base',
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

  const trades = JSON.parse(readFileSync(join(import.meta.dir, 'trades.json'), 'utf8')) as Table;
  const domain = readFileSync(join(import.meta.dir, '../docs/contribute/domain.md'), 'utf8');

  expect(withTable(domain, trades)).toBe(domain);
});
