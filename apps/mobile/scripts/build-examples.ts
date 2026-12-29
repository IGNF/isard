/**
 * The examples as the app holds them (`src/generated/`): each one's code bundled from `examples/<slug>/main.ts` with
 * the shared modules, isard left out (the page imports it from jsDelivr, the version of `packages/typescript`), its page's
 * markup and styles from its `index.html`; the documentation's groups and titles; the data files the examples read next
 * to them (the wind's GRIB2 files, the mall's GeoJSON, a model), found in their code, copied as the app's assets and
 * asked for by name; isard's entry points, from its package's `exports`.
 *
 *   bun run examples   (from apps/mobile; run again when an example changes)
 */

import { copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { basename, dirname, extname, join, resolve } from 'node:path';
import { CATEGORIES, EXAMPLES } from '../../../docs/examples/catalog.ts';
import { WORKER_SHIM } from '../../../packages/python/js/worker-shim.ts';
import { named } from '../../../scripts/docs/example-files.ts';

const app = resolve(import.meta.dir, '..');
const root = resolve(app, '../..');
const examples = join(root, 'examples');
const generated = join(app, 'src/generated');
const files = join(app, 'assets/files');

/** The examples the app cannot hold: a `.vpc` is told from its URL's extension, which the `blob:` URL of a file of the app
 * does not have */
const LEFT_OUT = new Set(['vpc']);

/** The data files found so far, by the name the pages ask for: two of the same name would be mistaken */
const data = new Map<string, string>();

/** Whether a file beside an example is its data, not its page nor its code */
const isData = (file: string): boolean => !['', '.html', '.css', '.ts', '.tsx', '.js'].includes(extname(file));

/** The examples by group, as the documentation's catalog lists them */
const groups = (): { title: string; examples: { slug: string; title: string }[] }[] =>
  CATEGORIES.map((title) => ({
    title,
    examples: EXAMPLES.filter((e) => e.category === title && !LEFT_OUT.has(e.slug)).map(({ slug, title }) => ({
      slug,
      title,
    })),
  }));

/** A page's styles (its links to the shared ones and its own) and its markup, without its scripts */
const pageOf = (slug: string): { style: string; body: string } => {
  const html = readFileSync(join(examples, slug, 'index.html'), 'utf8');
  const links = [...html.matchAll(/<link rel="stylesheet" href="([^"]+)"/g)].map((m) =>
    readFileSync(resolve(examples, slug, m[1] ?? ''), 'utf8'),
  );
  const own = [...html.matchAll(/<style>([\s\S]*?)<\/style>/g)].map((m) => m[1] ?? '');
  const body = (html.match(/<body>([\s\S]*)<\/body>/)?.[1] ?? '').replace(/<script[\s\S]*?<\/script>/g, '').trim();

  return { style: [...links, ...own].join('\n'), body };
};

/** An example's code, bundled without isard; its data files' names asked for from the app (`__isardFile`) */
const codeOf = async (slug: string): Promise<{ script: string; files: string[] }> => {
  const built = await Bun.build({
    entrypoints: [join(examples, slug, 'main.ts')],
    external: ['isard', 'isard/*'],
    format: 'esm',
    target: 'browser',
    minify: true,
  });

  if (!built.success) throw new Error(`${slug}: ${built.logs.join('\n')}`);

  const [output] = built.outputs;
  let script = (await output?.text()) ?? '';
  const used = new Set<string>();

  named(script).forEach((reference) => {
    const path = join(examples, slug, reference);

    if (!path.startsWith(examples) || !isData(path) || !existsSync(path)) return;

    const name = basename(path);

    if ((data.get(name) ?? path) !== path) throw new Error(`${path} and ${data.get(name)}: two data files of one name`);
    data.set(name, path);
    used.add(name);
    for (const quote of ['"', "'", '`']) {
      script = script.replaceAll(`${quote}${reference}${quote}`, `__isardFile(${JSON.stringify(name)})`);
    }
  });

  // A data file its code does not name whole (a name put together) would be asked of jsDelivr by the page
  const missed = readdirSync(join(examples, slug)).filter((file) => isData(file) && !used.has(file));

  if (missed.length) throw new Error(`${slug}: ${missed.join(', ')} not found in the example's code`);

  return { script, files: [...used] };
};

const { version: isardVersion, exports }: { version: string; exports: Record<string, string | { default: string }> } =
  JSON.parse(readFileSync(join(root, 'packages/typescript/package.json'), 'utf8'));
/** The modules of the package a page can import (`isard/military`), and their files; not its workers nor its wasm */
const entryPoints = Object.fromEntries(
  Object.entries(exports).flatMap(([name, target]) =>
    typeof target === 'object' && target.default.startsWith('./dist/')
      ? [[name.replace('.', 'isard'), target.default.slice('./'.length)]]
      : [],
  ),
);
const catalogue = groups().filter((g) => g.examples.length > 0);
const pages: Record<string, { style: string; body: string; script: string; files: string[] }> = {};

for (const { examples: list } of catalogue) {
  for (const { slug } of list) {
    if (!existsSync(join(examples, slug, 'main.ts'))) continue;
    pages[slug] = { ...pageOf(slug), ...(await codeOf(slug)) };
  }
}

mkdirSync(generated, { recursive: true });
mkdirSync(files, { recursive: true });

data.forEach((path, name) => {
  copyFileSync(path, join(files, name));
});

const header = '// Made by `bun run examples` (scripts/build-examples.ts): not to edit\n';
const shown = catalogue.map((g) => ({ ...g, examples: g.examples.filter((e) => pages[e.slug]) }));

writeFileSync(
  join(generated, 'examples.ts'),
  `${header}
/** The version of isard the pages load from jsDelivr */
export const ISARD_VERSION = ${JSON.stringify(isardVersion)};

/** isard's modules by the name they are imported by, and their files in its package */
export const ENTRY_POINTS: Record<string, string> = ${JSON.stringify(entryPoints, null, 2)};

/** Run before isard is imported, its workers coming from another origin (packages/python/js/worker-shim.ts) */
export const WORKER_SHIM = ${JSON.stringify(WORKER_SHIM)};

/** The examples by group, as the documentation lists them */
export const GROUPS: { title: string; examples: { slug: string; title: string }[] }[] = ${JSON.stringify(shown, null, 2)};

/** Each example's page: its styles, its markup, its code (isard imported), the data files it asks for */
export const PAGES: Record<string, { style: string; body: string; script: string; files: string[] }> = ${JSON.stringify(pages)};
`,
);
writeFileSync(
  join(generated, 'files.ts'),
  `${header}
/** The examples' data files, by name: the app's assets */
export const FILES: Record<string, number> = {
${[...data.keys()].map((name) => `  ${JSON.stringify(name)}: require('../../assets/files/${name}'),`).join('\n')}
};
`,
);

// The examples' pictures, made by `bun run thumbnails` (those there)
const thumbs = join(app, 'assets/thumbs');
const pictured = Object.keys(pages).filter((slug) => existsSync(join(thumbs, `${slug}.jpg`)));

writeFileSync(
  join(generated, 'thumbs.ts'),
  `${header}
/** The examples' pictures, by slug: the app's assets */
export const THUMBS: Record<string, number> = {
${pictured.map((slug) => `  ${JSON.stringify(slug)}: require('../../assets/thumbs/${slug}.jpg'),`).join('\n')}
};
`,
);

const size = Object.values(pages).reduce((sum, p) => sum + p.script.length + p.body.length + p.style.length, 0);

console.log(`${Object.keys(pages).length} examples, ${(size / 1024).toFixed(0)} KB of pages, isard ${isardVersion}`);
console.log(dirname(generated));
