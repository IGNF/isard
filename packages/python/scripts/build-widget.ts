/**
 * Bundles the widget's script (js/widget.ts) into
 * src/isard_map/static/widget.js, `isard` imported from jsDelivr at the version of `packages/typescript`. Committed: the
 * Python package is built without Bun. `--check` fails if the file is not the one the sources make (CI).
 */
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

const root = join(import.meta.dir, '..');
const out = join(root, 'src/isard_map/static/widget.js');
const {
  version,
  devDependencies,
  exports,
}: {
  version?: string;
  devDependencies?: Record<string, string>;
  exports: Record<string, string | { default: string }>;
} = JSON.parse(readFileSync(join(root, '../typescript/package.json'), 'utf8'));
/** milsymbol (MIT), which `isard/military` draws its symbols with, its version the one isard is tested with */
const milsymbol = devDependencies?.milsymbol;

if (!version || !milsymbol) throw new Error('packages/typescript/package.json: no version, or no milsymbol');

const built = await Bun.build({
  entrypoints: [join(root, 'js/widget.ts')],
  format: 'esm',
  minify: true,
  target: 'browser',
  plugins: [
    {
      name: 'isard-from-jsdelivr',
      setup: (build) => {
        // isard and its entry points (isard/geoplateforme…), from the same folder
        build.onResolve({ filter: /^milsymbol$/ }, () => ({
          path: `https://cdn.jsdelivr.net/npm/milsymbol@${milsymbol}/index.js`,
          external: true,
        }));
        build.onResolve({ filter: /^isard(\/[a-z/]+)?$/ }, ({ path }) => {
          const entry = exports[path.replace('isard', '.')];

          if (typeof entry !== 'object') throw new Error(`packages/typescript/package.json: no entry ${path}`);

          return {
            path: new URL(entry.default, `https://cdn.jsdelivr.net/npm/isard@${version}/`).href,
            external: true,
          };
        });
      },
    },
  ],
});
const [bundle] = built.outputs;

if (!built.success || !bundle) throw new AggregateError(built.logs, 'the widget did not build');

const text = `// Made by \`bun scripts/build-widget.ts\` from js/widget.ts: not to edit (isard ${version})\n${await bundle.text()}`;

if (process.argv.includes('--check')) {
  if (readFileSync(out, 'utf8') !== text) {
    console.error(
      'src/isard_map/static/widget.js is not the one the sources make: run `bun run build` in packages/python',
    );
    process.exit(1);
  }
} else {
  writeFileSync(out, text);
}
