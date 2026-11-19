/**
 * The paths of the crates the docs cite exist, checked in `bun run lint`: every `crates/…` path in the site's pages
 * (`docs/**`, its theme in `docs/.vitepress`), the READMEs and CONTRIBUTING.md. A file moved or renamed without its
 * mentions fails here rather than leaving a reader on a dead path. A path with a placeholder (`crates/<crate>/`, `*`)
 * is a pattern, not a path, and the CHANGELOG is history: neither is checked.
 *
 *   bun scripts/lint/doc-paths.ts
 */

import { existsSync, readdirSync, readFileSync, statSync } from 'node:fs';
import { join, relative } from 'node:path';

const root = join(import.meta.dir, '../..');
const SKIPPED = new Set(['node_modules', 'dist', 'public', 'cache', 'reference', 'target']);
const PATH = /crates\/[\w./-]+/g;

/** The files under a folder whose names match */
const filesOf = (dir: string, matches: RegExp): string[] =>
  readdirSync(dir).flatMap((name) => {
    const path = join(dir, name);

    if (statSync(path).isDirectory()) return SKIPPED.has(name) ? [] : filesOf(path, matches);

    return matches.test(name) ? [path] : [];
  });

/** The `crates/…` paths a text cites, without the punctuation after them; the patterns left out */
export const citedPaths = (text: string): string[] =>
  [...text.matchAll(PATH)]
    .filter((match) => !/[<*{]/.test(text[(match.index ?? 0) + match[0].length] ?? ''))
    .map((match) => match[0].replace(/[./]+$/, ''));

const sources = [
  ...filesOf(join(root, 'docs'), /\.(md|vue|ts|mts)$/),
  ...filesOf(join(root, 'crates'), /^README\.md$/),
  join(root, 'README.md'),
  join(root, 'CONTRIBUTING.md'),
];
const found = sources.flatMap((file) =>
  [...new Set(citedPaths(readFileSync(file, 'utf8')))]
    .filter((path) => !existsSync(join(root, path)))
    .map((path) => `${relative(root, file)} cites ${path}, which does not exist`),
);

if (found.length > 0) {
  console.error(`The paths the docs cite\n  ${found.join('\n  ')}`);
  process.exit(1);
}
console.log(`doc paths: the crates' paths of ${sources.length} pages exist`);
