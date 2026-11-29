/**
 * The paths the docs cite exist, checked in `bun run lint`: every path from the repository's root (`crates/…`,
 * `legacy/crates/…`, `packages/…`, `apps/…`, `bindings/…`, `scripts/…`, `examples/…`, `tests/…`, `docs/…`…) in the site's pages (`docs/**`, its theme in
 * `docs/.vitepress`), the READMEs, CONTRIBUTING.md, AGENTS.md and the skills and agents in `.agents/`. A README may cite a path from its own folder (a crate's
 * `tests/proj.rs`). A file moved or renamed without its mentions fails here rather than leaving a reader on a dead
 * path. A path with a placeholder (`crates/<crate>/`, `*`) is a pattern, not a path, what a command writes
 * (`tests/visual/out` and `report`, the site's `docs/public/live`, `sandbox` and `stackblitz`, a build's `dist` and
 * the package's `src/wasm`) is not there before it runs, and the CHANGELOG is history: none is checked. A path under
 * `.claude/` always fails, even where it exists: that folder is local to a machine and out of git, so a clone never
 * has it, and a reader sent there finds nothing.
 *
 *   bun scripts/lint/doc-paths.ts
 */

import { existsSync, readdirSync, readFileSync, statSync } from 'node:fs';
import { dirname, join, relative } from 'node:path';

const root = join(import.meta.dir, '../..');
const SKIPPED = new Set(['node_modules', 'dist', 'public', 'cache', 'reference', 'target']);
const PATH =
  /(?<![\w./@-])(?:crates|legacy|packages|apps|bindings|scripts|examples|tests|integrations|vendor|fuzz|docs)\/[\w./-]+/g;
/** A path under `.claude/`, local to a machine: never in a clone */
const LOCAL = /(?<![\w./@-])\.claude\/[\w./-]+/g;
/** What a command writes, absent until it runs */
const WRITTEN = /^(tests\/visual\/(out|report)|docs\/public\/(live|sandbox|stackblitz))\b|\/(dist|src\/wasm)(\/|$)/;

/** The files under a folder whose names match */
const filesOf = (dir: string, matches: RegExp): string[] =>
  readdirSync(dir).flatMap((name) => {
    const path = join(dir, name);

    if (statSync(path).isDirectory()) return SKIPPED.has(name) ? [] : filesOf(path, matches);

    return matches.test(name) ? [path] : [];
  });

/** The paths under `.claude/` a text cites, without the punctuation after them */
export const localPaths = (text: string): string[] =>
  [...text.matchAll(LOCAL)].map((match) => match[0].replace(/[./]+$/, ''));

/** The paths a text cites from the root, without the punctuation after them; the patterns left out */
export const citedPaths = (text: string): string[] =>
  [...text.matchAll(PATH)]
    .filter((match) => !/[<*{]/.test(text[(match.index ?? 0) + match[0].length] ?? ''))
    .map((match) => match[0].replace(/[./]+$/, ''))
    .filter((path) => !WRITTEN.test(path));

const sources = [
  ...filesOf(join(root, 'docs'), /\.(md|vue|ts|mts)$/),
  ...filesOf(join(root, 'crates'), /^README\.md$/),
  ...filesOf(join(root, 'legacy'), /^README\.md$/),
  ...filesOf(join(root, 'apps'), /^README\.md$/),
  ...filesOf(join(root, 'bindings'), /^README\.md$/),
  ...filesOf(join(root, 'scripts'), /^README\.md$/),
  // The skills and agents of code assistants: a stale path there is a guide that misleads
  ...filesOf(join(root, '.agents'), /\.md$/),
  join(root, 'AGENTS.md'),
  join(root, 'README.md'),
  join(root, 'CONTRIBUTING.md'),
];
const found = sources.flatMap((file) => {
  const text = readFileSync(file, 'utf8');
  const missing = [...new Set(citedPaths(text))]
    .filter((path) => !existsSync(join(root, path)) && !existsSync(join(dirname(file), path)))
    .map((path) => `${relative(root, file)} cites ${path}, which does not exist`);
  const local = [...new Set(localPaths(text))].map(
    (path) => `${relative(root, file)} cites ${path}, which is local to a machine: no clone has it`,
  );

  return [...missing, ...local];
});

if (found.length > 0) {
  console.error(`The paths the docs cite\n  ${found.join('\n  ')}`);
  process.exit(1);
}
console.log(`doc paths: the paths of ${sources.length} pages exist`);
