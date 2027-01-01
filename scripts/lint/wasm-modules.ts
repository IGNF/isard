/**
 * The WebAssembly modules are listed once, in `scripts/build/modules.ts`; what repeats them is written from it. Checked
 * in `bun run lint` and first thing in `bun run build`:
 *
 * - every crate of `bindings/` has its row, or its reason not to ship (`NOT_SHIPPED`), and every row its crate;
 * - the files' URLs in `packages/typescript/src/engine-loader.ts` and the table of `docs/architecture.md` are those of
 *   the rows (`--write` writes them again);
 * - the engine's size quoted in the README is within 10 % of its row's.
 *
 *   bun scripts/lint/wasm-modules.ts            check
 *   bun scripts/lint/wasm-modules.ts --write    and write the URLs and the table again
 */

import { existsSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileOf, isEmbedded, loadedOf, MODULES, NOT_SHIPPED, type WasmModule } from '../build/modules.ts';

const root = join(import.meta.dir, '../..');
const TABLE = 'scripts/build/modules.ts';
const WRITE = 'bun scripts/lint/wasm-modules.ts --write';

/** The rows and the crates' folders that do not match, each with what to do about it */
export const unmatched = (modules: WasmModule[], notShipped: string[], folders: string[]): string[] => {
  const rows = modules.map(({ folder }) => folder);

  return [
    ...folders
      .filter((folder) => !rows.includes(folder) && !notShipped.includes(folder))
      .map((folder) => `bindings/${folder} has no row in ${TABLE}: copy one (\`MODULES\`)`),
    ...[...rows, ...notShipped]
      .filter((folder) => !folders.includes(folder))
      .map((folder) => `${TABLE} names bindings/${folder}, which has no Cargo.toml`),
  ];
};

/** Each fetched module's URL, a line of `FILES` in `engine-loader.ts` */
export const urlLines = (modules: WasmModule[]): string =>
  modules
    .filter((module) => !isEmbedded(module))
    .map(fileOf)
    .map((file) => `  '${file}': () => new URL('./${file}', import.meta.url),\n`)
    .join('');

/** The modules' table of `docs/architecture.md` */
export const markdownTable = (modules: WasmModule[]): string => {
  const rows = modules.map(
    (module) =>
      `| \`${fileOf(module)}\` | \`bindings/${module.folder}\` | ~${Math.round(module.kilobytes)} KB | ${loadedOf(module)} | ${module.what} |\n`,
  );

  return `\n| Module | Crate | Size (gzip) | Loaded | What it does |\n|---|---|---|---|---|\n${rows.join('')}\n`;
};

/** A text with what is between its lines `start` and `end` replaced; undefined when it has not both */
export const withSection = (text: string, start: string, end: string, section: string): string | undefined => {
  const from = text.indexOf(`${start}\n`);
  const to = text.indexOf(end, from);

  return from < 0 || to < 0 ? undefined : text.slice(0, from + start.length + 1) + section + text.slice(to);
};

/** The sections written from the rows */
const SECTIONS = [
  {
    file: 'packages/typescript/src/engine-loader.ts',
    start: `  // The modules: written by \`${WRITE}\` from ${TABLE}`,
    end: '  // The modules: end',
    section: urlLines(MODULES),
  },
  {
    file: 'docs/architecture.md',
    start: `<!-- modules: written by \`${WRITE}\` from ${TABLE} -->`,
    end: '<!-- modules: end -->',
    section: markdownTable(MODULES),
  },
];

/** What is wrong with the engine's size quoted in the README */
const readmeProblems = (): string[] => {
  const quoted = /some (\d+) KB gzipped through WebGPU/.exec(readFileSync(join(root, 'README.md'), 'utf8'))?.[1];
  const measured = MODULES.find(({ name }) => name === 'isard_webgpu')?.kilobytes;

  if (!quoted || !measured) return ["README.md: the engine's size not found (`some <n> KB gzipped through WebGPU`)"];

  return Math.abs(Number(quoted) - measured) / measured > 0.1
    ? [`README.md quotes the engine at ${quoted} KB, it is ${measured} KB: update the figure`]
    : [];
};

if (import.meta.main) {
  const folders = readdirSync(join(root, 'bindings')).filter((folder) =>
    existsSync(join(root, 'bindings', folder, 'Cargo.toml')),
  );
  const found = [...unmatched(MODULES, Object.keys(NOT_SHIPPED), folders), ...readmeProblems()];

  SECTIONS.forEach(({ file, start, end, section }) => {
    const text = readFileSync(join(root, file), 'utf8');
    const written = withSection(text, start, end, section);

    if (written === undefined) found.push(`${file}: the lines around the modules are gone: \`${start.trim()}\``);
    else if (written !== text && process.argv.includes('--write')) writeFileSync(join(root, file), written);
    else if (written !== text) found.push(`${file} is not written from ${TABLE}: run \`${WRITE}\``);
  });

  if (found.length > 0) {
    console.error(`The WebAssembly modules (${TABLE})\n  ${found.join('\n  ')}`);
    process.exit(1);
  }
  console.log(`wasm modules: ${MODULES.length} rows, a crate each, the URLs and the docs' table written from them`);
}
