/**
 * Every request of the SDK goes through `util/fetch.ts` (`request`, `fetchOk`), which holds the page's rules
 * (`setAllowedOrigins`, `setRequestHeaders`): a `fetch` called directly anywhere else in `packages/typescript/src`
 * would leave a closed network, or ask a private source without its token. No build needed.
 *
 *   bun scripts/lint/bare-fetch.ts    lists the bare calls and fails if there is one (`bun run lint`)
 */
import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';

const SOURCES = join(import.meta.dir, '../../packages/typescript/src');
const HOLDS_THE_RULES = 'util/fetch.ts';

/** The page's own `fetch`, by its name or a global's; another object's method of that name is not one */
const BARE = /(?:^|[^\w.$])(?:(?:globalThis|window|self)\.)?fetch\s*\(/;
const COMMENT = /^\s*(?:\/\/|\/?\*)/;

/** The numbers of the lines of a source calling `fetch` directly */
export const bareFetches = (source: string): number[] =>
  source.split('\n').flatMap((line, i) => (BARE.test(line) && !COMMENT.test(line) ? [i + 1] : []));

if (import.meta.main) {
  // `generated/wasm/`: wasm-bindgen's own loaders, given the bytes the SDK downloaded
  const files = readdirSync(SOURCES, { recursive: true, encoding: 'utf8' }).filter(
    (file) => /\.tsx?$/.test(file) && !file.startsWith('generated/wasm/') && file !== HOLDS_THE_RULES,
  );
  const found = files.flatMap((file) =>
    bareFetches(readFileSync(join(SOURCES, file), 'utf8')).map((line) => `packages/typescript/src/${file}:${line}`),
  );

  if (found.length > 0) {
    found.forEach((place) => {
      console.error(`${place}: a bare fetch; call \`request\` or \`fetchOk\` of ${HOLDS_THE_RULES}`);
    });
    process.exit(1);
  }

  console.log(`bare-fetch: ${files.length} sources ask through ${HOLDS_THE_RULES}`);
}
