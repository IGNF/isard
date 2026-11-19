/**
 * The examples as StackBlitz projects (`docs/public/stackblitz/<slug>/<version>.json`, written by scripts/docs/docs.ts):
 * for the TypeScript, React and web component versions, the example's page and script with the files they reach (the
 * shared helpers, its data), in the repository's layout, run by Vite with isard from npm. The page's "Open in
 * StackBlitz" posts one to stackblitz.com (`docs/.vitepress/theme/stackblitz.ts`). An example reaching a file that is
 * not text (a GRIB2, a zipped Shapefile, a model) has none: StackBlitz's posted projects take text only.
 */
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join, relative } from 'node:path';
import { EXAMPLES } from '../../docs/examples/catalog.ts';
import { collect } from './example-files.ts';

const root = join(import.meta.dir, '../..');
const examples = join(root, 'examples');
const target = join(root, 'docs/public/stackblitz');
const { version }: { version: string } = JSON.parse(
  readFileSync(join(root, 'packages/typescript/package.json'), 'utf8'),
);

/** The versions exported, their folder and script in `examples/` */
const VERSIONS = {
  typescript: { folder: (slug: string) => slug, script: 'main.ts' },
  react: { folder: (slug: string) => `react/${slug}`, script: 'main.tsx' },
  element: { folder: (slug: string) => `element/${slug}`, script: 'main.ts' },
} as const;

/** The npm packages an example may import besides isard, and their versions */
const PACKAGES: Record<string, string> = {
  react: '^19.0.0',
  'react-dom': '^19.0.0',
  three: '^0.187.0',
  milsymbol: '3.0.5',
};

rmSync(target, { recursive: true, force: true });

let written = 0;

for (const { slug, title, description } of EXAMPLES) {
  for (const [name, { folder, script }] of Object.entries(VERSIONS)) {
    const dir = folder(slug);

    if (!existsSync(join(examples, dir, script))) continue;

    const files = collect(join(dir, 'index.html'));
    const sources = files && collect(join(dir, script));

    if (!files || !sources) continue;
    sources.forEach((text, path) => {
      files.set(path, text);
    });

    // The page runs its source, not the repository's build of it
    const page = files.get(join(dir, 'index.html')) ?? '';

    files.set(join(dir, 'index.html'), page.replace(/src="[^"]*\/dist\/[^"]*\.js"/, `src="./${script}"`));

    const code = [...files.values()].join('\n');
    const dependencies = Object.fromEntries([
      ['isard', `^${version}`],
      ...Object.entries(PACKAGES).filter(([pkg]) => new RegExp(`from '${pkg}(/[^']*)?'`).test(code)),
    ]);
    const project = {
      title: `${title} · isard`,
      description,
      template: 'node',
      // Opened on the example's script
      open: `examples/${dir}/${script}`,
      files: {
        ...Object.fromEntries([...files].map(([path, text]) => [`examples/${path}`, text])),
        'index.html': `<!doctype html>\n<script>location.replace('./examples/${dir}/');</script>\n`,
        'vite.config.ts': "import isard from 'isard/vite';\n\nexport default { plugins: [isard()] };\n",
        'tsconfig.json': `${JSON.stringify(
          {
            compilerOptions: {
              target: 'ES2022',
              module: 'ESNext',
              moduleResolution: 'bundler',
              jsx: 'react-jsx',
              strict: true,
              skipLibCheck: true,
              allowImportingTsExtensions: true,
              noEmit: true,
            },
            include: ['examples'],
          },
          null,
          2,
        )}\n`,
        'package.json': `${JSON.stringify(
          {
            name: `isard-example-${slug}`,
            private: true,
            type: 'module',
            scripts: { dev: 'vite', build: 'vite build' },
            dependencies,
            devDependencies: { vite: '^7.0.0' },
          },
          null,
          2,
        )}\n`,
      },
    };
    const out = join(target, slug, `${name}.json`);

    mkdirSync(dirname(out), { recursive: true });
    writeFileSync(out, JSON.stringify(project));
    written += 1;
  }
}

console.log(`${written} StackBlitz projects in ${relative(root, target)}`);
