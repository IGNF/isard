/**
 * The widgets (`packages/ui`) stand on isard's public API, checked in `bun run lint`: their sources import `isard` and
 * `isard/react` by their name, React, and each other, never a file of the map's package. A web team changes them
 * without knowing the map's code, and an application can write as much.
 *
 *   bun scripts/lint/widgets.ts    lists the imports out of place and fails if there is one
 */
import { readdirSync, readFileSync } from 'node:fs';
import { join, normalize } from 'node:path';

const SOURCES = join(import.meta.dir, '../../packages/ui/src');
const ALLOWED = new Set(['isard', 'isard/react', 'react', 'react-dom']);

/** The imports of a file of `src/` (its path from there) that leave it for something else than `ALLOWED` */
export const outOfPlace = (file: string, text: string): string[] =>
  [...text.matchAll(/(?:from |import |import |import\()'([^']+)'/g)]
    .map(([, path = '']) => path)
    .filter((path) => (path.startsWith('.') ? normalize(join(file, '..', path)).startsWith('..') : !ALLOWED.has(path)));

if (import.meta.main) {
  const problems = readdirSync(SOURCES, { recursive: true, encoding: 'utf8' })
    .filter((file) => /\.tsx?$/.test(file))
    .flatMap((file) =>
      outOfPlace(file, readFileSync(join(SOURCES, file), 'utf8')).map((path) => `packages/ui/src/${file}: ${path}`),
    );

  if (problems.length > 0) {
    console.error(`The widgets import more than isard's public API:\n${problems.join('\n')}`);
    process.exit(1);
  }
  console.log("widgets: on isard's public API alone");
}
