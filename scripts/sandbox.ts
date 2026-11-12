/**
 * What the site's sandbox (`/sandbox`, docs/.vitepress/theme/SandboxPage.vue) runs and types an example with, written by
 * scripts/docs.ts into docs/public/sandbox: the package as it is built (`isard/`, its modules, engines and workers,
 * loaded by the browser as they are), the import map naming its entry points (`imports.json`, from its `exports`), its
 * declarations for the editor (`types.json`, path → text, as `node_modules/isard/` holds them), and each example's
 * TypeScript and web component versions (`examples/<slug>.<version>.json`: its page, the TypeScript files it imports;
 * its styles and data read from the site's copy of the examples, `live/`).
 */
import { cpSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join, relative } from 'node:path';
import { EXAMPLES } from '../docs/examples/catalog.ts';
import { collect } from './example-files.ts';

const root = join(import.meta.dir, '..');
const dist = join(root, 'packages/isard/dist');
const target = join(root, 'docs/public/sandbox');

rmSync(target, { recursive: true, force: true });
mkdirSync(target, { recursive: true });
// The modules, engines and workers; not the source maps nor the declarations (in types.json)
cpSync(dist, join(target, 'isard'), {
  recursive: true,
  filter: (source) => !/\.(map|d\.ts)$/.test(source),
});

/** The package's entry points, as `exports` names them, to its files in the copy */
const { exports }: { exports: Record<string, unknown> } = JSON.parse(
  readFileSync(join(root, 'packages/isard/package.json'), 'utf8'),
);
const imports = Object.fromEntries(
  Object.entries(exports).flatMap(([key, value]) => {
    const file = typeof value === 'object' && value !== null ? Reflect.get(value, 'default') : value;

    return typeof file === 'string' && file.startsWith('./dist/') && file.endsWith('.js') && !key.includes('worker')
      ? [[key === '.' ? 'isard' : `isard/${key.slice(2)}`, `isard/${file.slice('./dist/'.length)}`]]
      : [];
  }),
);

writeFileSync(join(target, 'imports.json'), JSON.stringify(imports));

/** Every declaration file of the package, by its path in it */
const declarations = (dir: string): [string, string][] =>
  readdirSync(dir, { withFileTypes: true }).flatMap((entry): [string, string][] => {
    const path = join(dir, entry.name);

    if (entry.isDirectory()) return declarations(path);

    return entry.name.endsWith('.d.ts') ? [[relative(dist, path), readFileSync(path, 'utf8')]] : [];
  });

writeFileSync(join(target, 'types.json'), JSON.stringify(Object.fromEntries(declarations(dist))));

/** The versions the sandbox runs: their folder in `examples/` */
const VERSIONS = { typescript: (slug: string) => slug, element: (slug: string) => `element/${slug}` };
let examples = 0;

mkdirSync(join(target, 'examples'));
EXAMPLES.forEach(({ slug, title }) => {
  Object.entries(VERSIONS).forEach(([version, folder]) => {
    const dir = folder(slug);

    if (!existsSync(join(root, 'examples', dir, 'main.ts'))) return;

    const reached = collect(join(dir, 'index.html'), { skipBinary: true });
    const sources = collect(join(dir, 'main.ts'), { skipBinary: true });
    const files = Object.fromEntries([...(sources ?? [])].filter(([path]) => path.endsWith('.ts')));

    writeFileSync(
      join(target, 'examples', `${slug}.${version}.json`),
      JSON.stringify({ title, entry: join(dir, 'main.ts'), page: reached?.get(join(dir, 'index.html')) ?? '', files }),
    );
    examples += 1;
  });
});
console.log(`the sandbox's package and ${examples} examples in ${relative(root, target)}`);
