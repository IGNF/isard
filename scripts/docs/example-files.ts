/**
 * The files an example's page reaches (paths relative to `examples/`, and their text): its script, the shared helpers
 * it imports, its styles and the data it fetches; for its StackBlitz projects (scripts/docs/stackblitz.ts) and the site's
 * sandbox (scripts/docs/sandbox.ts)
 */
import { existsSync, readFileSync, statSync } from 'node:fs';
import { dirname, join, normalize } from 'node:path';

const examples = join(import.meta.dir, '../../examples');

/** An example's versions run by a browser's page: their folder in `examples/` and their script */
export const VERSIONS = {
  typescript: { folder: (slug: string) => slug, script: 'main.ts' },
  react: { folder: (slug: string) => `react/${slug}`, script: 'main.tsx' },
  element: { folder: (slug: string) => `element/${slug}`, script: 'main.ts' },
} as const;

/** Relative paths a file names (its imports, its styles, the data it fetches: `'../shared/page.ts'`,
 * `'seine.gpx'`), those of files found from its folder kept by `collect` */
export const named = (text: string): string[] =>
  [...text.matchAll(/['"`]((?:\.{1,2}\/)?[\w.-]+(?:\/[\w.-]+)*\.[a-z0-9]+)['"`?#]/gi)].map((m) => m[1] ?? '');

/** Whether bytes are text StackBlitz takes (UTF-8 without NUL) */
export const isText = (bytes: Buffer): boolean =>
  !bytes.includes(0) && Buffer.from(bytes.toString('utf8')).equals(bytes);

/** The files a version reaches from `entry` and their text; undefined when one is not text, unless `skipBinary` (the
 * sandbox reads those from the site) */
export const collect = (entry: string, { skipBinary = false } = {}): Map<string, string> | undefined => {
  const files = new Map<string, string>();
  const queue = [entry];

  while (queue.length > 0) {
    const path = queue.pop() ?? '';

    if (files.has(path)) continue;

    const full = join(examples, path);

    if (!full.startsWith(examples) || !existsSync(full) || !statSync(full).isFile()) continue;

    const bytes = readFileSync(full);

    if (!isText(bytes)) {
      if (skipBinary) continue;

      return undefined;
    }

    const text = bytes.toString('utf8');

    files.set(path, text);
    // Its own built script (the page's `dist/` one) stands for its source, found below
    named(text)
      .filter((p) => !p.includes('/dist/'))
      .forEach((p) => {
        queue.push(normalize(join(dirname(path), p)));
      });
  }

  return files;
};
