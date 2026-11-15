/**
 * The examples as the app holds them (`src/generated/`): each one's code bundled from `examples/<slug>/main.ts` with
 * the shared modules, isard left out (the page imports it from jsDelivr, the version of `packages/typescript`), its page's
 * markup and styles from its `index.html`; the documentation's groups and titles; the data files examples read next
 * to them (the wind's GRIB2 files, the mall's GeoJSON, a model), copied as the app's assets and asked for by name.
 *
 *   bun run examples   (from apps/mobile; run again when an example changes)
 */

import { copyFileSync, existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { basename, dirname, join, resolve } from 'node:path';

const app = resolve(import.meta.dir, '..');
const root = resolve(app, '../..');
const examples = join(root, 'examples');
const generated = join(app, 'src/generated');
const files = join(app, 'assets/files');

/** The examples' local data files: a reference in the code (a quoted name) and where the file is */
const DATA: Record<string, string> = {
  'gfs-wind-10m.grib2': 'wind/gfs-wind-10m.grib2',
  '../wind/gfs-wind-10m.grib2': 'wind/gfs-wind-10m.grib2',
  'arome-wind-10m.grib2': 'wind-france/arome-wind-10m.grib2',
  'les-4-temps.geojson': 'mall/les-4-temps.geojson',
  'wind-turbine.glb': 'models/wind-turbine.glb',
  'discovery.glb': 'smithsonian/discovery.glb',
};

/** The documentation's groups of examples and their titles, as its navigation lists them */
const groups = (): { title: string; examples: { slug: string; title: string }[] }[] => {
  const config = readFileSync(join(root, 'docs/.vitepress/config.ts'), 'utf8');
  const block = config.slice(config.indexOf('const examples:'));
  const found: { title: string; examples: { slug: string; title: string }[] }[] = [];

  for (const line of block.split('\n').slice(1)) {
    const group = line.match(/^\s{4}'([^']+)',\s*$/);
    const example = line.match(/^\s{6}\['([^']+)',\s*'([a-z0-9-]+)'\]/);

    if (group?.[1]) found.push({ title: group[1], examples: [] });
    else if (example?.[1] && example[2]) found.at(-1)?.examples.push({ title: example[1], slug: example[2] });
    if (line.startsWith('];')) break;
  }

  return found;
};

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

  Object.entries(DATA).forEach(([reference, path]) => {
    const name = basename(path);

    for (const quote of ['"', "'", '`']) {
      const literal = `${quote}${reference}${quote}`;

      if (script.includes(literal)) {
        script = script.split(literal).join(`__isardFile(${JSON.stringify(name)})`);
        used.add(name);
      }
    }
  });

  return { script, files: [...used] };
};

const isardVersion = JSON.parse(readFileSync(join(root, 'packages/typescript/package.json'), 'utf8')).version as string;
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

const names = [...new Set(Object.values(DATA).map((path) => basename(path)))];

names.forEach((name) => {
  const path = Object.values(DATA).find((p) => basename(p) === name) ?? '';

  copyFileSync(join(examples, path), join(files, name));
});

const header = '// Made by `bun run examples` (scripts/build-examples.ts): not to edit\n';
const shown = catalogue.map((g) => ({ ...g, examples: g.examples.filter((e) => pages[e.slug]) }));

writeFileSync(
  join(generated, 'examples.ts'),
  `${header}
/** The version of isard the pages load from jsDelivr */
export const ISARD_VERSION = ${JSON.stringify(isardVersion)};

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
${names.map((name) => `  ${JSON.stringify(name)}: require('../../assets/files/${name}'),`).join('\n')}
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
