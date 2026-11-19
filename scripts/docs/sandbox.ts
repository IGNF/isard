/**
 * What the site's sandbox (`/sandbox`, docs/.vitepress/theme/SandboxPage.vue) runs and types an example with, written
 * by scripts/docs/docs.ts into docs/public/sandbox: the package as it is built (`isard/`, its modules, engines and workers,
 * loaded by the browser as they are), React as modules (`react/`, its package being CommonJS), the import map naming
 * their entry points (`imports.json`), their declarations for the editor (`types.json`, by their path in
 * `node_modules/`), isard-map's Python modules for Pyodide (`python.json`), and each example's TypeScript, web
 * component, React and Python versions (`examples/<slug>.<version>.json`: its page, the files it imports, its code and
 * the JSON it imports, edited; its styles and data read from the site's copy of the examples, `live/`).
 */
import { cpSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join, relative } from 'node:path';
import { EXAMPLES } from '../../docs/examples/catalog.ts';
import { readBricks } from './bricks.ts';
import { collect } from './example-files.ts';

const root = join(import.meta.dir, '../..');
const dist = join(root, 'packages/typescript/dist');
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
  readFileSync(join(root, 'packages/typescript/package.json'), 'utf8'),
);
const imports = Object.fromEntries(
  Object.entries(exports).flatMap(([key, value]) => {
    const file = typeof value === 'object' && value !== null ? Reflect.get(value, 'default') : value;

    return typeof file === 'string' && file.startsWith('./dist/') && file.endsWith('.js') && !key.includes('worker')
      ? [[key === '.' ? 'isard' : `isard/${key.slice(2)}`, `isard/${file.slice('./dist/'.length)}`]]
      : [];
  }),
);

/** Every declaration file under `dir`, by its path from `node_modules/` (`prefix`) */
const declarations = (dir: string, prefix: string): [string, string][] =>
  readdirSync(dir, { withFileTypes: true }).flatMap((entry): [string, string][] => {
    const path = join(dir, entry.name);

    if (entry.isDirectory()) return entry.name === 'node_modules' ? [] : declarations(path, `${prefix}/${entry.name}`);

    return entry.name.endsWith('.d.ts') ? [[`${prefix}/${entry.name}`, readFileSync(path, 'utf8')]] : [];
  });

// isard's and React's, for the editor (React's from the examples' own `@types`)
writeFileSync(
  join(target, 'types.json'),
  JSON.stringify(
    Object.fromEntries([
      ...declarations(dist, 'isard'),
      ...['react', 'react-dom'].flatMap((name) =>
        declarations(join(root, 'examples/node_modules/@types', name), `@types/${name}`),
      ),
    ]),
  ),
);

/**
 * React as modules for the browser (its package is CommonJS): `react`, `react/jsx-runtime`, `react-dom` and
 * `react-dom/client` bundled together, one React shared by the four (and by `isard/react`), each module naming its
 * exports as the package has them
 */
const REACT = {
  react: 'react',
  'react/jsx-runtime': 'jsx-runtime',
  'react-dom': 'react-dom',
  'react-dom/client': 'react-dom-client',
};
const entries = join(target, '.react');

mkdirSync(entries);

const from = join(root, 'examples');
const sources = Object.entries(REACT).map(([name, file]) => {
  const path = Bun.resolveSync(name, from);
  const names = Object.keys(require(path)).filter((key) => /^[A-Za-z_$][\w$]*$/.test(key) && key !== 'default');
  const source = join(entries, `${file}.js`);

  writeFileSync(
    source,
    `import all from ${JSON.stringify(path)};\nexport default all;\nexport const { ${names.join(', ')} } = all;\n`,
  );

  return source;
});
const bundled = await Bun.build({
  entrypoints: sources,
  outdir: join(target, 'react'),
  splitting: true,
  minify: true,
  format: 'esm',
  define: { 'process.env.NODE_ENV': '"production"' },
});

if (!bundled.success) throw new AggregateError(bundled.logs, "the sandbox's React could not be bundled");
rmSync(entries, { recursive: true });
Object.entries(REACT).forEach(([name, file]) => {
  imports[name] = `react/${file}.js`;
});
writeFileSync(join(target, 'imports.json'), JSON.stringify(imports));
// The bricks read from the examples' code (scripts/docs/bricks.ts), the palette's with those of the page
writeFileSync(join(target, 'bricks.json'), JSON.stringify(readBricks()));

// isard-map, the Python package, for Pyodide: its modules by name
const python = join(root, 'packages/python/src/isard_map');

writeFileSync(
  join(target, 'python.json'),
  JSON.stringify(
    Object.fromEntries(
      readdirSync(python)
        .filter((name) => name.endsWith('.py'))
        .map((name) => [name, readFileSync(join(python, name), 'utf8')]),
    ),
  ),
);

/** The versions the sandbox runs: their folder in `examples/` and their script */
const VERSIONS: Record<string, { folder: (slug: string) => string; script: string }> = {
  typescript: { folder: (slug) => slug, script: 'main.ts' },
  element: { folder: (slug) => `element/${slug}`, script: 'main.ts' },
  react: { folder: (slug) => `react/${slug}`, script: 'main.tsx' },
};
let examples = 0;

mkdirSync(join(target, 'examples'));
EXAMPLES.forEach(({ slug, title }) => {
  Object.entries(VERSIONS).forEach(([version, { folder, script }]) => {
    const dir = folder(slug);

    if (!existsSync(join(root, 'examples', dir, script))) return;

    const reached = collect(join(dir, 'index.html'), { skipBinary: true });
    const scripts = collect(join(dir, script), { skipBinary: true });
    const files = Object.fromEntries([...(scripts ?? [])].filter(([path]) => /\.(tsx?|json)$/.test(path)));

    writeFileSync(
      join(target, 'examples', `${slug}.${version}.json`),
      JSON.stringify({ title, entry: join(dir, script), page: reached?.get(join(dir, 'index.html')) ?? '', files }),
    );
    examples += 1;
  });

  // The Python version: its script alone, run by Pyodide, its map drawn by the notebook widget's script
  const py = join('python', `${slug}.py`);

  if (existsSync(join(root, 'examples', py))) {
    const files = { [py]: readFileSync(join(root, 'examples', py), 'utf8') };

    writeFileSync(
      join(target, 'examples', `${slug}.python.json`),
      JSON.stringify({ title, entry: py, page: '', files }),
    );
    examples += 1;
  }
});
console.log(`the sandbox's package and ${examples} examples in ${relative(root, target)}`);
