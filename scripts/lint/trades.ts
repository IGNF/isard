/**
 * The trades' rule (docs/contribute/domain.md, "The rules"), checked in `bun run lint`: the code is cut into trades
 * (geodesy, cartography, city…) declared in `scripts/lint/trades.json`, each with the trades it may use.
 *
 * - The names stay aligned: every folder of a checked tree is a trade of the table or a folder of the base, and every
 *   trade's folder and Rust place exists.
 * - The graph holds: an import from one trade's folder into another's is declared in the table (`uses`), and the
 *   declared graph has no cycle.
 * - The docs say it: the table of docs/contribute/domain.md is made from `trades.json` (`--write` makes it again).
 *
 * Each checked tree is a `Tree` (its folders and the imports between them): the SDK's sources, its tests, the crates'
 * dependencies on each other, and the modules of the page's engine (`bindings/engine/src`, the exports of a trade in
 * the module of its name). The modules of `crates/domain/layers/src` are checked between themselves
 * (`moduleProblems`): each belongs to a trade or to the base, an import into another trade's module or crate is
 * declared (`uses`), and none closes a cycle, between modules or between trades, but those left to break
 * (`cyclesLeft`), a list that only shrinks.
 *
 *   bun scripts/lint/trades.ts            check
 *   bun scripts/lint/trades.ts --write    and make domain.md's table again
 */

import { existsSync, readdirSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import { dirname, join, normalize, relative } from 'node:path';

const root = join(import.meta.dir, '../..');

export interface Trade {
  /** What it holds, as the docs' table says it */
  about: string;
  /** Its folder in the SDK's sources and tests */
  ts: string;
  /** Where it lives in Rust: crates, modules */
  rust: string[];
  /** The trades it may import */
  uses: string[];
}

export interface Table {
  /** The base's folders: the SDK's sources and tests', its Rust places, as a trade's, and the engine's modules that are
   * no trade's */
  base: { about: string; src: string[]; test: string[]; rust: string[]; engine: string[] };
  trades: Record<string, Trade>;
  /** The imports between the layers' Rust modules that close a cycle, of modules or of trades, left to break */
  cyclesLeft: CycleLeft[];
}

/** An import from a Rust module into another that closes a cycle, and why it is there */
export interface CycleLeft {
  from: string;
  to: string;
  why: string;
}

/** An import from one trade into another: the file importing, the file imported */
export interface Edge {
  from: string;
  to: string;
  file: string;
  imported: string;
}

/** A tree of code cut by trade: its folders, the trades they belong to, the imports between them */
export interface Tree {
  /** As the messages name it */
  name: string;
  /** Its first-level folders */
  folders: string[];
  /** The folders it may hold that are no trade */
  base: string[];
  /** The folder of a trade, from the table; none when the trade has none in this tree */
  folderOf: (trade: Trade) => string | undefined;
  /** The imports between its trades (none for a tree whose graph is not checked) */
  edges: Edge[];
}

/** The nodes a graph's node reaches through its edges */
const reached = (graph: Record<string, string[]>, from: string): Set<string> => {
  const seen = new Set<string>();
  const walk = (node: string) =>
    (graph[node] ?? []).forEach((next) => {
      if (seen.has(next)) return;
      seen.add(next);
      walk(next);
    });

  walk(from);

  return seen;
};

/** The cycles of a graph given as each node's successors: each the nodes that reach one another, sorted (a node
 * using itself is one) */
export const cycles = (graph: Record<string, string[]>): string[][] => {
  const nodes = [...new Set([...Object.keys(graph), ...Object.values(graph).flat()])].sort();
  const reach = new Map(nodes.map((node) => [node, reached(graph, node)]));
  const parts = nodes
    .filter((node) => reach.get(node)?.has(node))
    .map((node) => nodes.filter((other) => reach.get(node)?.has(other) && reach.get(other)?.has(node)));

  return [...new Map(parts.map((part) => [part.join(), part])).values()];
};

/** What is wrong with a table and the trees cut by it */
export const problems = (table: Table, trees: Tree[], exists: (path: string) => boolean): string[] => {
  const names = Object.keys(table.trades);
  const declared = Object.fromEntries(Object.entries(table.trades).map(([name, trade]) => [name, trade.uses]));
  const unknownUses = Object.entries(declared).flatMap(([name, uses]) =>
    uses.filter((use) => !names.includes(use)).map((use) => `${name} uses ${use}, which is no trade of the table`),
  );
  const declaredCycles = cycles(declared).map((cycle) => `the declared uses have a cycle between ${cycle.join(', ')}`);
  const rustPlaces = [...Object.entries(table.trades), ['the base', table.base] as const];
  const rustMissing = rustPlaces.flatMap(([name, { rust }]) =>
    rust.filter((path) => !exists(path)).map((path) => `${name}: its Rust place ${path} does not exist`),
  );
  const perTree = trees.flatMap((tree) => {
    const tradeFolders = new Map(
      Object.entries(table.trades).flatMap(([name, trade]) => {
        const folder = tree.folderOf(trade);

        return folder === undefined ? [] : [[folder, name] as const];
      }),
    );
    const stray = tree.folders
      .filter((folder) => !tradeFolders.has(folder) && !tree.base.includes(folder))
      .map(
        (folder) => `${tree.name}: ${folder}/ is neither a trade of scripts/lint/trades.json nor a folder of the base`,
      );
    const missing = [...tradeFolders]
      .filter(([folder]) => !tree.folders.includes(folder))
      .map(([folder, name]) => `${tree.name}: the trade ${name} has no folder ${folder}/`);
    const undeclared = tree.edges
      .filter((edge) => !(declared[edge.from] ?? []).includes(edge.to))
      .map((edge) => `${tree.name}: ${edge.file} imports ${edge.imported}: ${edge.from} → ${edge.to} is not declared`);
    const graph: Record<string, string[]> = {};
    tree.edges.forEach((edge) => {
      graph[edge.from] = [...new Set([...(graph[edge.from] ?? []), edge.to])];
    });
    const importCycles = cycles(graph).map(
      (cycle) => `${tree.name}: the imports have a cycle between ${cycle.join(', ')}`,
    );

    return [...stray, ...missing, ...undeclared, ...importCycles];
  });

  return [...unknownUses, ...declaredCycles, ...rustMissing, ...perTree];
};

/** The relative specifiers of a TypeScript source: its imports and re-exports, static, dynamic and side-effect */
export const specifiers = (source: string): string[] =>
  [...source.matchAll(/(?:\bfrom\s*|\bimport\s*\(\s*|\bimport\s+)['"](\.{1,2}\/[^'"]+)['"]/g)].flatMap(
    (match) => match[1] ?? [],
  );

const sourcesUnder = (dir: string): string[] =>
  readdirSync(dir, { recursive: true, encoding: 'utf8' })
    .filter((file) => /\.tsx?$/.test(file))
    .map((file) => join(dir, file));

const foldersOf = (dir: string): string[] =>
  readdirSync(dir, { withFileTypes: true })
    .filter((entry) => entry.isDirectory())
    .map((entry) => entry.name)
    .sort();

/** The SDK's sources: the imports between trade folders checked */
const typescriptSources = (table: Table): Tree => {
  const src = join(root, 'packages/typescript/src');
  const generated = join(src, 'generated');
  // The trades' folders again under `generated/`, once `bun run api` has written them (`wasm/`: the modules' bindings)
  const generatedFolders = existsSync(generated) ? foldersOf(generated).filter((folder) => folder !== 'wasm') : [];
  const tradeOfFolder = new Map(Object.entries(table.trades).map(([name, trade]) => [trade.ts, name]));
  const tradeOf = (file: string) => {
    // A generated file is of the trade its path under `generated/` names
    const path = relative(src, file)
      .replace(/^generated\//, '')
      .split('/');

    return path.length > 1 ? tradeOfFolder.get(path[0] ?? '') : undefined;
  };
  const edges = sourcesUnder(src).flatMap((file) => {
    const from = tradeOf(file);

    if (from === undefined) return [];

    return specifiers(readFileSync(file, 'utf8')).flatMap((specifier) => {
      const imported = normalize(join(dirname(file), specifier));
      const to = tradeOf(imported);

      return to === undefined || to === from
        ? []
        : [{ from, to, file: relative(root, file), imported: relative(root, imported) }];
    });
  });

  return {
    name: 'packages/typescript/src',
    folders: [...new Set([...foldersOf(src), ...generatedFolders])],
    base: table.base.src,
    folderOf: (trade) => trade.ts,
    edges,
  };
};

/** The SDK's tests: in the same folders as the sources, a test may import any trade */
const typescriptTests = (table: Table): Tree => ({
  name: 'packages/typescript/test',
  folders: foldersOf(join(root, 'packages/typescript/test')),
  base: table.base.test,
  folderOf: (trade) => trade.ts,
  edges: [],
});

/** The folders whose tests use each file (`users`: a file's path under `test/` and the test files' texts by path): a
 * helper or a fixture of `test/shared/` used by one folder only belongs in that folder */
export const loneSharedFiles = (shared: string[], tests: Map<string, string>): string[] =>
  shared.flatMap((file) => {
    const folders = new Set(
      [...tests]
        .filter(([path, text]) => !path.startsWith('shared/') && text.includes(file))
        .map(([path]) => (path.includes('/') ? (path.split('/')[0] ?? '') : '.')),
    );

    return folders.size > 1
      ? []
      : [
          folders.size === 0
            ? `packages/typescript/test/${file}: used by no test`
            : `packages/typescript/test/${file}: used by ${[...folders].join('')} only, its place is there`,
        ];
  });

/** The tests' shared helpers and fixtures, each used by several folders */
const sharedTestProblems = (): string[] => {
  const test = join(root, 'packages/typescript/test');
  const files = readdirSync(join(test, 'shared'), { recursive: true, encoding: 'utf8' })
    .map((file) => `shared/${file}`)
    .filter((file) => statSync(join(test, file)).isFile());
  const tests = new Map(
    readdirSync(test, { recursive: true, encoding: 'utf8' })
      .filter((file) => /\.tsx?$/.test(file))
      .map((file) => [file, readFileSync(join(test, file), 'utf8')] as const),
  );

  return loneSharedFiles(files, tests);
};

/** The crates a `Cargo.toml` depends on by path (`[dependencies]` and a target's, not the tests' and benchmarks'): the
 * folders under `crates/`, by name (a crate's folder name is unique across its levels) */
export const crateDependencies = (manifest: string): string[] => {
  let section = '';

  return manifest.split('\n').flatMap((line) => {
    const header = /^\s*\[([^\]]+)\]/.exec(line);

    if (header) {
      section = header[1] ?? '';

      return [];
    }

    // `../<crate>` or `../../<level>/<crate>`: the crate is the path's last folder
    const path = /\bpath\s*=\s*"(?:\.\.\/)+(?:[\w-]+\/)*([\w-]+)"/.exec(line);

    return /(^|\.)dependencies$/.test(section) && path?.[1] ? [path[1]] : [];
  });
};

/** The folders gathering crates: one folder per level */
const CRATE_ROOTS = ['crates/domain', 'crates/technique', 'crates/systems'];

/** The crates under `crates/` and the dependencies between them: a crate is a trade's when its folder is among the
 * trade's Rust places (`crates/domain/geodesy`), the others belong to none */
const rustCrates = (table: Table): Tree => {
  const placeOf = new Map(
    CRATE_ROOTS.flatMap((dir) => foldersOf(join(root, dir)).map((crate) => [crate, `${dir}/${crate}`] as const)),
  );
  const tradeOfCrate = new Map(
    Object.entries(table.trades).flatMap(([name, trade]) =>
      trade.rust
        .filter((path) => /^crates\/(domain|technique|systems)\/[\w-]+$/.test(path))
        .map((path) => [path.slice(path.lastIndexOf('/') + 1), name] as const),
    ),
  );
  const edges = [...placeOf].flatMap(([crate, place]) => {
    const from = tradeOfCrate.get(crate);
    const manifest = join(root, place, 'Cargo.toml');

    if (from === undefined || !existsSync(manifest)) return [];

    return crateDependencies(readFileSync(manifest, 'utf8')).flatMap((dependency) => {
      const to = tradeOfCrate.get(dependency);

      return to === undefined || to === from
        ? []
        : [{ from, to, file: `${place}/Cargo.toml`, imported: placeOf.get(dependency) ?? dependency }];
    });
  });

  return { name: 'crates', folders: [], base: [], folderOf: () => undefined, edges };
};

/** The page's engine, whose modules carry the trades' names */
const ENGINE = 'bindings/engine/src';

/** The page's engine cut by module (`modules`: those each imports): a module is a trade's, by its name, or the base's; a
 * trade without an export has none */
export const engineTree = (table: Table, modules: Record<string, string[]>): Tree => {
  const tradeOf = new Map(Object.entries(table.trades).map(([name, trade]) => [trade.ts, name]));
  const edges = Object.entries(modules).flatMap(([module, uses]) => {
    const from = tradeOf.get(module);

    if (from === undefined) return [];

    return uses.flatMap((used) => {
      const to = tradeOf.get(used);

      return to === undefined ? [] : [{ from, to, file: `${ENGINE}/${module}`, imported: `crate::${used}` }];
    });
  });

  return {
    name: ENGINE,
    folders: Object.keys(modules),
    base: table.base.engine,
    folderOf: (trade) => (modules[trade.ts] === undefined ? undefined : trade.ts),
    edges,
  };
};

/** The layers' crate, its modules checked between themselves */
const LAYERS = 'crates/domain/layers/src';

/** The base's module that assembles the trades into a map: it imports them, none of them imports it */
const ASSEMBLY = 'layered_map';

/** A Rust source without its comments nor its unit tests */
export const shippedCode = (source: string): string =>
  (source.split(/^#\[cfg\((?:all\()?test\b.*\n(?:#\[.*\n)*(?:pub(?:\([^)]*\))? )?mod tests\b/m)[0] ?? '').replace(
    /\/\/.*$/gm,
    '',
  );

/** A text without its `{…}` groups, nested ones included */
const withoutGroups = (text: string): string => {
  const shorter = text.replace(/\{[^{}]*\}/g, '');

  return shorter === text ? text : withoutGroups(shorter);
};

/** The modules of its own crate a Rust source uses (`crate::<module>`, `crate::{<module>…}`) and isard's other crates
 * (`isard_geodesy`), its comments and its unit tests left out */
export const cratePaths = (source: string): string[] => {
  const code = shippedCode(source);
  const paths = [...code.matchAll(/\bcrate::([a-z]\w*)|\b(isard_[a-z_]+)\b/g)].flatMap(
    ([, module, crate]) => module ?? crate ?? [],
  );
  const grouped = code
    .split(/\bcrate::\{/)
    .slice(1)
    .flatMap((rest) => withoutGroups(rest.split(';')[0] ?? '').split(','))
    .flatMap((path) => /^\s*([a-z]\w*)/.exec(path)?.[1] ?? []);

  return [...new Set([...paths, ...grouped])];
};

/** The trade of each module of the crate's sources `dir`, by its name, and of each crate, by its Rust name
 * (`isard_geodesy`) */
const tradesOfRustNames = (table: Table, dir: string): Map<string, string> =>
  new Map(
    Object.entries(table.trades).flatMap(([name, trade]) =>
      trade.rust.map((path) => {
        const rustName = path.startsWith(`${dir}/`)
          ? path.slice(dir.length + 1).replace(/\.rs$/, '')
          : `isard_${path.slice(path.lastIndexOf('/') + 1).replaceAll('-', '_')}`;

        return [rustName, name] as const;
      }),
    ),
  );

/** What is wrong between the Rust modules of `dir` (`modules`: those each imports): one of no trade and not of the
 * base, one importing the assembled map (`ASSEMBLY`), an import between trades neither declared nor listed in
 * `cyclesLeft`, a cycle not listed there, an import listed there that closes none any more */
export const moduleProblems = (table: Table, dir: string, modules: Record<string, string[]>): string[] => {
  const placed = new Set(
    [...table.base.rust, ...Object.values(table.trades).flatMap((trade) => trade.rust)]
      .filter((path) => path.startsWith(`${dir}/`))
      .map((path) => path.slice(dir.length + 1).replace(/\.rs$/, '')),
  );
  const stray = Object.keys(modules)
    .filter((module) => !placed.has(module))
    .map((module) => `${dir}: ${module} is of no trade of scripts/lint/trades.json nor of the base (\`rust\`)`);
  const importers = Object.entries(modules)
    .filter(([, uses]) => uses.includes(ASSEMBLY))
    .map(
      ([module]) => `${dir}: ${module} imports ${ASSEMBLY}, which assembles the trades: it imports them, not they it`,
    );
  const declared = Object.fromEntries(Object.entries(table.trades).map(([name, trade]) => [name, trade.uses]));
  const tradeOf = tradesOfRustNames(table, dir);
  // The imports from a trade into another that `uses` does not declare
  const undeclared = Object.entries(modules).flatMap(([from, uses]) =>
    uses.flatMap((to) => {
      const [importer, imported] = [tradeOf.get(from), tradeOf.get(to)];

      return importer === undefined ||
        imported === undefined ||
        importer === imported ||
        declared[importer]?.includes(imported)
        ? []
        : [{ from, to, importer, imported }];
    }),
  );
  const unlisted = undeclared
    .filter(({ from, to }) => !table.cyclesLeft.some((edge) => edge.from === from && edge.to === to))
    .map(({ from, to, importer, imported }) => {
      const rule = `${dir}: ${from} imports ${to}: ${importer} → ${imported} is not declared`;

      return reached(declared, imported).has(importer) ? `${rule}, and would close a cycle between trades` : rule;
    });
  /** Whether an import would close a cycle between trades, were it declared */
  const closesTradeCycle = (edge: CycleLeft) =>
    undeclared.some(
      ({ from, to, importer, imported }) =>
        from === edge.from && to === edge.to && reached(declared, imported).has(importer),
    );
  const cyclesWithout = (left: CycleLeft[]) =>
    cycles(
      Object.fromEntries(
        Object.entries(modules).map(([from, uses]) => [
          from,
          uses.filter((to) => !left.some((edge) => edge.from === from && edge.to === to)),
        ]),
      ),
    );
  const found = cyclesWithout(table.cyclesLeft).map(
    (cycle) => `${dir}: the modules have a cycle between ${cycle.join(', ')}`,
  );
  const unneeded = table.cyclesLeft
    .filter(
      (edge) =>
        !modules[edge.from]?.includes(edge.to) ||
        (!closesTradeCycle(edge) &&
          !cyclesWithout(table.cyclesLeft.filter((other) => other !== edge)).some(
            (cycle) => cycle.includes(edge.from) && cycle.includes(edge.to),
          )),
    )
    .map((edge) => `${dir}: ${edge.from} → ${edge.to} closes no cycle any more: take it out of \`cyclesLeft\``);

  return [...stray, ...importers, ...unlisted, ...found, ...unneeded];
};

/** The modules of a crate's sources `dir`, each with those it imports and isard's other crates it uses; the crate's root
 * gathers them */
export const rustModules = (dir: string): Record<string, string[]> => {
  const src = join(root, dir);
  const modules: Record<string, string[]> = {};

  readdirSync(src, { recursive: true, encoding: 'utf8' })
    .filter((file) => file.endsWith('.rs') && file !== 'lib.rs')
    .forEach((file) => {
      const module = file.split('/')[0]?.replace(/\.rs$/, '') ?? '';
      const uses = cratePaths(readFileSync(join(src, file), 'utf8')).filter((other) => other !== module);

      modules[module] = [...new Set([...(modules[module] ?? []), ...uses])];
    });

  return modules;
};

/** The trees checked */
const trees = (table: Table): Tree[] => [
  typescriptSources(table),
  typescriptTests(table),
  rustCrates(table),
  engineTree(table, rustModules(ENGINE)),
];

const DOMAIN = join(root, 'docs/contribute/domain.md');
const START = '<!-- trades: made by `bun scripts/lint/trades.ts --write` from scripts/lint/trades.json -->';
const END = '<!-- trades: end -->';

/** The table of docs/contribute/domain.md, from `trades.json` */
export const markdownTable = (table: Table): string => {
  const code = (paths: string[]) => (paths.length > 0 ? paths.map((path) => `\`${path}\``).join(', ') : '—');
  const rows = Object.entries(table.trades).map(
    ([name, trade]) =>
      `| **${name}** | ${trade.about} | \`src/${trade.ts}/\` | ${code(trade.rust)} | ${trade.uses.length > 0 ? trade.uses.join(', ') : '—'} |`,
  );

  return [
    START,
    '',
    '| Trade | What it holds | TypeScript | Rust | Uses |',
    '|---|---|---|---|---|',
    ...rows,
    `| *base* | ${table.base.about} | ${code(table.base.src.map((folder) => `src/${folder}/`))}, the files at the root of \`src/\` | ${code(table.base.rust)} | |`,
    '',
    END,
  ].join('\n');
};

/** domain.md with its table made from `trades.json`; undefined when it has no markers */
export const withTable = (markdown: string, table: Table): string | undefined => {
  const start = markdown.indexOf(START);
  const end = markdown.indexOf(END);

  return start < 0 || end < start
    ? undefined
    : markdown.slice(0, start) + markdownTable(table) + markdown.slice(end + END.length);
};

const isStrings = (value: unknown): value is string[] =>
  Array.isArray(value) && value.every((item) => typeof item === 'string');
const isRecord = (value: unknown): value is Record<string, unknown> => typeof value === 'object' && value !== null;

/** What is malformed in a table read from JSON: each faulty field named */
export const tableErrors = (value: unknown): string[] => {
  if (!isRecord(value)) return ['not an object'];

  const { base, trades, cyclesLeft } = value;
  const baseErrors = !isRecord(base)
    ? ['base: not an object']
    : [
        ...(typeof base.about === 'string' ? [] : ['base.about: not a string']),
        ...(['src', 'test', 'rust', 'engine'] as const).flatMap((key) =>
          isStrings(base[key]) ? [] : [`base.${key}: not a list of names`],
        ),
      ];
  const tradeErrors = !isRecord(trades)
    ? ['trades: not an object']
    : Object.entries(trades).flatMap(([name, trade]) =>
        !isRecord(trade)
          ? [`trades.${name}: not an object`]
          : [
              ...(['about', 'ts'] as const).flatMap((key) =>
                typeof trade[key] === 'string' ? [] : [`trades.${name}.${key}: not a string`],
              ),
              ...(['rust', 'uses'] as const).flatMap((key) =>
                isStrings(trade[key]) ? [] : [`trades.${name}.${key}: not a list of names`],
              ),
            ],
      );

  const isCycleLeft = (edge: unknown) =>
    isRecord(edge) && (['from', 'to', 'why'] as const).every((key) => typeof edge[key] === 'string');
  const cycleErrors =
    Array.isArray(cyclesLeft) && cyclesLeft.every(isCycleLeft)
      ? []
      : ['cyclesLeft: not a list of imports (`from`, `to`, `why`)'];

  return [...baseErrors, ...tradeErrors, ...cycleErrors];
};

/** A table read from JSON, checked field by field */
export const isTable = (value: unknown): value is Table => tableErrors(value).length === 0;

if (import.meta.main) {
  const read: unknown = JSON.parse(readFileSync(join(import.meta.dir, 'trades.json'), 'utf8'));

  if (!isTable(read)) {
    console.error(`scripts/lint/trades.json is malformed\n  ${tableErrors(read).join('\n  ')}`);
    process.exit(1);
  }

  const table = read;
  const found = [
    ...problems(table, trees(table), (path) => existsSync(join(root, path))),
    ...moduleProblems(table, LAYERS, rustModules(LAYERS)),
    ...sharedTestProblems(),
  ];
  const markdown = readFileSync(DOMAIN, 'utf8');
  const made = withTable(markdown, table);

  if (made === undefined) found.push(`docs/contribute/domain.md has no table of the trades between its markers`);
  else if (process.argv.includes('--write')) writeFileSync(DOMAIN, made);
  else if (made !== markdown)
    found.push(
      'docs/contribute/domain.md: its table of the trades is not that of scripts/lint/trades.json (`bun scripts/lint/trades.ts --write`)',
    );

  if (found.length > 0) {
    console.error(`The trades (docs/contribute/domain.md, scripts/lint/trades.json)\n  ${found.join('\n  ')}`);
    process.exit(1);
  }
  console.log(
    `trades: ${Object.keys(table.trades).length} trades, their imports as declared, without a cycle, the engine's modules named as they are; ${table.cyclesLeft.length} imports between the layers' Rust modules left to break (cyclesLeft)`,
  );
}
