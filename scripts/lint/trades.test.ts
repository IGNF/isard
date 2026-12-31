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
  engineTree,
  isTable,
  loneSharedFiles,
  markdownTable,
  moduleProblems,
  problems,
  specifiers,
  type Table,
  type Tree,
  tableErrors,
  withTable,
} from './trades.ts';

const trade = (ts: string, uses: string[] = []) => ({ about: ts, ts, rust: [], uses });
const table: Table = {
  base: { about: 'the shell', src: ['map', 'util'], test: ['shared'], rust: [], engine: ['camera'] },
  trades: { geodesy: trade('geodesy'), data: trade('data', ['geodesy']), cartography: trade('cartography', ['data']) },
  cyclesLeft: [],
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

  test("the engine's modules: a trade's by its name, or the base's, their imports as the trades'", () => {
    const found = (modules: Record<string, string[]>) => problems(table, [engineTree(table, modules)], exists);

    expect(found({ camera: ['data'], cartography: ['data', 'camera'], data: [] })).toEqual([]);
    expect(found({ basemap: [], data: ['cartography'] })).toEqual([
      'bindings/engine/src: basemap/ is neither a trade of scripts/lint/trades.json nor a folder of the base',
      'bindings/engine/src: bindings/engine/src/data imports crate::cartography: data → cartography is not declared',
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

test("a crate's dependencies on the others, its tests' and benchmarks' left out", () => {
  const manifest = [
    '[dependencies]',
    'isard-engine = { path = "../engine" }',
    'isard-geodesy = { path = "../../../crates/domain/geodesy" }',
    'lidar = { package = "isard-lidar", path = "../lidar" }',
    'serde_json = "1"',
    '[target.\'cfg(target_arch = "wasm32")\'.dependencies]',
    'tiles3d = { package = "isard-tiles3d", path = "../tiles3d" }',
    '[dev-dependencies]',
    'isard-tools = { path = "../tools" }',
  ].join('\n');

  expect(crateDependencies(manifest)).toEqual(['engine', 'geodesy', 'lidar', 'tiles3d']);
});

test('a malformed table names its faulty field', () => {
  const malformed = {
    base: { about: 'b', src: [], test: 'x', rust: [], engine: [] },
    trades: { city: { about: 'c', ts: 'city', rust: [] } },
    cyclesLeft: [{ from: 'xyz' }],
  };

  expect(isTable(table)).toBe(true);
  expect(tableErrors(malformed)).toEqual([
    'base.test: not a list of names',
    'trades.city.uses: not a list of names',
    'cyclesLeft: not a list of imports (`from`, `to`, `why`)',
  ]);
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

describe("the Rust modules of the layers' crate", () => {
  const left = (from: string, to: string) => ({ from, to, why: 'to break' });
  const layers: Table = {
    ...table,
    base: { ...table.base, rust: ['layers/src/style'] },
    trades: { ...table.trades, cartography: { ...trade('cartography'), rust: ['layers/src/xyz', 'layers/src/tiles'] } },
  };

  test("a source's imports read, its comments and its unit tests left out", () => {
    const source = [
      'use crate::xyz::grid;',
      '// crate::relief is only named',
      "fn size(frame: &crate::Frame<'_>) -> crate::style::Size {}",
      '#[cfg(all(test, feature = "native"))]',
      'mod tests {',
      '    use crate::city::Roofs;',
      '}',
    ].join('\n');

    expect(cratePaths(source)).toEqual(['xyz', 'style']);
  });

  test("a group's modules read, and isard's other crates", () => {
    const source = 'use crate::{city::{Roofs, models}, xyz::grid};\nuse isard_geodesy::body::Body;';

    expect(cratePaths(source)).toEqual(['isard_geodesy', 'city', 'xyz']);
  });

  test.each(['pub', 'pub(super)', 'pub(in crate::city)'])(
    'unit tests other modules use (`%s`) left out',
    (visibility) => {
      const source = `use crate::xyz::grid;\n#[cfg(test)]\n${visibility} mod tests {\n    use crate::city::Roofs;\n}`;

      expect(cratePaths(source)).toEqual(['xyz']);
    },
  );

  test('a module of no trade fails', () => {
    expect(moduleProblems(layers, 'layers/src', { xyz: [], tiles: ['xyz'], sky: [] })).toEqual([
      'layers/src: sky is of no trade of scripts/lint/trades.json nor of the base (`rust`)',
    ]);
  });

  test('a module importing the assembled map fails', () => {
    expect(moduleProblems(layers, 'layers/src', { xyz: ['layered_map'], tiles: [], style: [] })).toEqual([
      'layers/src: xyz imports layered_map, which assembles the trades: it imports them, not they it',
    ]);
  });

  describe('an import into another trade', () => {
    const { geodesy, data, cartography } = layers.trades;

    if (!geodesy || !data || !cartography) throw new Error('a trade missing from the table');

    // cartography uses data, data uses geodesy, geodesy uses none
    const trades: Table = {
      ...layers,
      trades: {
        geodesy: { ...geodesy, rust: ['domain/geodesy'] },
        data: { ...data, rust: ['layers/src/mvt'] },
        cartography: { ...cartography, uses: ['data'] },
        lidar: { ...trade('lidar'), rust: ['layers/src/lidar'] },
      },
    };
    const found = (modules: Record<string, string[]>, cyclesLeft: Table['cyclesLeft'] = []) =>
      moduleProblems({ ...trades, cyclesLeft }, 'layers/src', modules);

    test('passes when declared, a module or a crate', () => {
      expect(found({ xyz: ['mvt', 'tiles', 'style'], mvt: ['isard_geodesy'] })).toEqual([]);
    });

    test('fails when not declared', () => {
      expect(found({ xyz: ['isard_geodesy'], lidar: ['xyz'] })).toEqual([
        'layers/src: xyz imports isard_geodesy: cartography → geodesy is not declared',
        'layers/src: lidar imports xyz: lidar → cartography is not declared',
      ]);
    });

    test('that closes a cycle between trades fails unless it is listed', () => {
      expect(found({ mvt: ['xyz'] })).toEqual([
        'layers/src: mvt imports xyz: data → cartography is not declared, and would close a cycle between trades',
      ]);
      expect(found({ mvt: ['xyz'] }, [left('mvt', 'xyz')])).toEqual([]);
    });

    test('listed though it closes no cycle fails: it is to declare', () => {
      expect(found({ lidar: ['xyz'] }, [left('lidar', 'xyz')])).toEqual([
        'layers/src: lidar → xyz closes no cycle any more: take it out of `cyclesLeft`',
      ]);
    });
  });

  test('a cycle fails unless it is listed', () => {
    const modules = { tiles: ['style', 'xyz'], style: ['tiles'], xyz: [] };

    expect(moduleProblems(layers, 'layers/src', modules)).toEqual([
      'layers/src: the modules have a cycle between style, tiles',
    ]);
    expect(moduleProblems({ ...layers, cyclesLeft: [left('style', 'tiles')] }, 'layers/src', modules)).toEqual([]);
  });

  test('a cycle listed that is gone fails: the list only shrinks', () => {
    const unneeded = 'layers/src: style → tiles closes no cycle any more: take it out of `cyclesLeft`';
    const listed = { ...layers, cyclesLeft: [left('style', 'tiles')] };

    expect(moduleProblems(listed, 'layers/src', { tiles: ['style'], style: [] })).toEqual([unneeded]);
    expect(moduleProblems(listed, 'layers/src', { tiles: [], style: ['tiles'] })).toEqual([unneeded]);
  });
});
