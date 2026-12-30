/**
 * Everything generated of the package is in `packages/typescript/src/generated/`, and nothing there is written by hand.
 * A file says which it is by the header its generator writes: `bun run api`'s (wasm-facade), wasm-bindgen's, or the
 * build's for a module's bytes. The folder is not in git: a file written by hand there would be lost, and a generated
 * one elsewhere read as code to maintain. The `.ts`, `.tsx` and `.js` files only: the others hold no such header. No build needed: without the folder, only the rest of the sources is checked.
 *
 *   bun scripts/lint/generated-folder.ts    lists the files out of place and fails if there is one (`bun run lint`)
 */
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { GENERATED, MADE_BY, SOURCES } from '../build/api/model.ts';

const root = join(import.meta.dir, '../..');

/** How each generator starts its files */
const HEADERS = [
  `// ${MADE_BY}`,
  // wasm-bindgen: a module's bindings, then its declarations
  '/* @ts-self-types=',
  '/* tslint:disable */',
  // scripts/build/build.ts: an embedded module's bytes, and their declaration
  /^\/\*\* \w+_bg\.wasm in base64/,
];

/** Whether a source starts with a generator's header */
export const isGenerated = (source: string): boolean =>
  HEADERS.some((header) => (typeof header === 'string' ? source.startsWith(header) : header.test(source)));

/** What is wrong with a source at `path` (from the root), undefined where it is in its place */
export const outOfPlace = (path: string, source: string): string | undefined => {
  const inFolder = path.startsWith(`${GENERATED}/`);

  if (inFolder === isGenerated(source)) return undefined;

  return inFolder
    ? `${path}: no generator's header; a file written by hand goes outside ${GENERATED}/`
    : `${path}: a generated file outside ${GENERATED}/; delete it if an older build left it, else write it there`;
};

if (import.meta.main) {
  const files = [SOURCES, 'packages/ui/src'].flatMap((folder) =>
    readdirSync(join(root, folder), { recursive: true, encoding: 'utf8' })
      .filter((file) => /\.(tsx?|js)$/.test(file))
      .map((file) => `${folder}/${file}`),
  );
  const found = files.flatMap((file) => outOfPlace(file, readFileSync(join(root, file), 'utf8')) ?? []);

  if (found.length > 0) {
    console.error(`The generated files and those written by hand\n  ${found.join('\n  ')}`);
    process.exit(1);
  }

  const generated = files.filter((file) => file.startsWith(`${GENERATED}/`)).length;

  console.log(
    existsSync(join(root, GENERATED))
      ? `generated folder: ${generated} generated files in ${GENERATED}/, ${files.length - generated} written by hand outside it`
      : `generated folder: ${files.length} files written by hand, ${GENERATED}/ not built yet`,
  );
}
