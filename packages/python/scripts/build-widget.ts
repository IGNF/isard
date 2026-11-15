/**
 * Bundles the widget's script (js/widget.ts: the page of `isard-react-native`, its messages the widget's) into
 * src/isard_map/static/widget.js, `isard` imported from jsDelivr at the version of `packages/typescript`. Committed: the
 * Python package is built without Bun. `--check` fails if the file is not the one the sources make (CI).
 */
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { MILSYMBOL_URL } from '../../react-native/src/html.ts';

const root = join(import.meta.dir, '..');
const out = join(root, 'src/isard_map/static/widget.js');
const isard: unknown = JSON.parse(readFileSync(join(root, '../typescript/package.json'), 'utf8'));
const version =
  typeof isard === 'object' && isard !== null && 'version' in isard && typeof isard.version === 'string'
    ? isard.version
    : undefined;

if (!version) throw new Error('no version in packages/typescript/package.json');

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
        // milsymbol, which isard/military's symbols are drawn with, at the version isard is tested with
        build.onResolve({ filter: /^milsymbol$/ }, () => ({
          path: MILSYMBOL_URL,
          external: true,
        }));
        build.onResolve({ filter: /^isard(\/[a-z]+)?$/ }, ({ path }) => ({
          path: `https://cdn.jsdelivr.net/npm/isard@${version}/dist/${path === 'isard' ? 'index' : path.slice('isard/'.length)}.js`,
          external: true,
        }));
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
