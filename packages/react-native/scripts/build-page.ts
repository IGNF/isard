/**
 * Bundles the page's script (src/page-main.ts, `isard` left to the page's import map) into src/page-script.ts, a
 * string the app's components put in the page's HTML: Metro and the web bundlers take the package's sources as they
 * are. `--check` fails if the file is not the one the sources make (CI).
 */
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

const root = join(import.meta.dir, '..');
const out = join(root, 'src/page-script.ts');
const built = await Bun.build({
  entrypoints: [join(root, 'src/page-main.ts')],
  external: ['isard', 'isard/*'],
  format: 'esm',
  minify: true,
  target: 'browser',
});
const [bundle] = built.outputs;

if (!built.success || !bundle) throw new AggregateError(built.logs, 'the page did not build');

const isard: unknown = JSON.parse(readFileSync(join(root, '../isard/package.json'), 'utf8'));
const version =
  typeof isard === 'object' && isard !== null && 'version' in isard && typeof isard.version === 'string'
    ? isard.version
    : undefined;

if (!version) throw new Error('no version in packages/isard/package.json');

const text = `// Made by \`bun run build\` from src/page-main.ts: not to edit
/** The page's script, \`isard\` and its entry points imported from the page's import map */
export const PAGE_SCRIPT = ${JSON.stringify(await bundle.text())};
/** The version of isard the page loads by default */
export const ISARD_VERSION = ${JSON.stringify(version)};
`;

if (process.argv.includes('--check')) {
  if (readFileSync(out, 'utf8') !== text) {
    console.error('src/page-script.ts is not the one the sources make: run `bun run build` in packages/react-native');
    process.exit(1);
  }
} else {
  writeFileSync(out, text);
}
