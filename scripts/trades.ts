/**
 * The trades' rule (docs/contribute/domain.md, "The rules"), checked in `bun run lint`: the code is cut into trades
 * (geodesy, cartography, city…) declared in `scripts/trades.json`, each with the trades it may use.
 *
 * - The names stay aligned: every folder of a checked tree is a trade of the table or a folder of the base, and every
 *   trade's folder and Rust place exists.
 * - The graph holds: an import from one trade's folder into another's is declared in the table (`uses`), and the
 *   declared graph has no cycle.
 * - The docs say it: the table of docs/contribute/domain.md is made from `trades.json` (`--write` makes it again).
 *
 * Each checked tree is a `Tree` (its folders and the imports between them): the SDK's sources and its tests today. A
 * Rust tree (`crates/core/src/<trade>/`, the engine's `render/<trade>/`, its `crate::<trade>` paths) is one more entry
 * of `trees()`, read the same way.
 *
 *   bun scripts/trades.ts            check
 *   bun scripts/trades.ts --write    and make domain.md's table again
 */

import { existsSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join, normalize, relative } from 'node:path';

const root = join(import.meta.dir, '..');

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
  base: { about: string; src: string[]; test: string[] };
  trades: Record<string, Trade>;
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
  /** The trade of each folder, from the table */
  folderOf: (trade: Trade) => string;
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
  const rustMissing = Object.entries(table.trades).flatMap(([name, trade]) =>
    trade.rust.filter((path) => !exists(path)).map((path) => `${name}: its Rust place ${path} does not exist`),
  );
  const perTree = trees.flatMap((tree) => {
    const tradeFolders = new Map(Object.entries(table.trades).map(([name, trade]) => [tree.folderOf(trade), name]));
    const stray = tree.folders
      .filter((folder) => !tradeFolders.has(folder) && !tree.base.includes(folder))
      .map((folder) => `${tree.name}: ${folder}/ is neither a trade of scripts/trades.json nor a folder of the base`);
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
  const tradeOfFolder = new Map(Object.entries(table.trades).map(([name, trade]) => [trade.ts, name]));
  const tradeOf = (file: string) => {
    const path = relative(src, file).split('/');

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
    folders: foldersOf(src),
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

/** The trees checked: the Rust ones go here */
const trees = (table: Table): Tree[] => [typescriptSources(table), typescriptTests(table)];

const DOMAIN = join(root, 'docs/contribute/domain.md');
const START = '<!-- trades: made by `bun scripts/trades.ts --write` from scripts/trades.json -->';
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
    '| Trade | What it holds | TypeScript | Rust today | Uses |',
    '|---|---|---|---|---|',
    ...rows,
    `| *base* | ${table.base.about} | ${code(table.base.src.map((folder) => `src/${folder}/`))}, the files at the root of \`src/\` | | |`,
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

if (import.meta.main) {
  const table = JSON.parse(readFileSync(join(import.meta.dir, 'trades.json'), 'utf8')) as Table;
  const found = problems(table, trees(table), (path) => existsSync(join(root, path)));
  const markdown = readFileSync(DOMAIN, 'utf8');
  const made = withTable(markdown, table);

  if (made === undefined) found.push(`docs/contribute/domain.md has no table of the trades between its markers`);
  else if (process.argv.includes('--write')) writeFileSync(DOMAIN, made);
  else if (made !== markdown)
    found.push(
      'docs/contribute/domain.md: its table of the trades is not that of scripts/trades.json (`bun scripts/trades.ts --write`)',
    );

  if (found.length > 0) {
    console.error(`The trades (docs/contribute/domain.md, scripts/trades.json)\n  ${found.join('\n  ')}`);
    process.exit(1);
  }
  console.log(`trades: ${Object.keys(table.trades).length} trades, their imports as declared, without a cycle`);
}
