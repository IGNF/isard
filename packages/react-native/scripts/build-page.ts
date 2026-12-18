/**
 * Bundles the page's script (src/page-main.ts, `isard` left to the page's import map) into src/page-script.ts, a
 * string the app's components put in the page's HTML: Metro and the web bundlers take the package's sources as they
 * are. `--check` fails if the file is not the one the sources make (CI).
 */
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

const root = join(import.meta.dir, '..');
const out = join(root, 'src/page-script.ts');
const built = await Bun.build({
  entrypoints: [join(root, 'src/page-main.ts')],
  external: ['isard', 'isard/*', 'milsymbol'],
  format: 'esm',
  minify: true,
  target: 'browser',
});
const [bundle] = built.outputs;

if (!built.success || !bundle) throw new AggregateError(built.logs, 'the page did not build');

const isard: unknown = JSON.parse(readFileSync(join(root, '../typescript/package.json'), 'utf8'));
const version =
  typeof isard === 'object' && isard !== null && 'version' in isard && typeof isard.version === 'string'
    ? isard.version
    : undefined;

if (!version) throw new Error('no version in packages/typescript/package.json');

const text = `// Made by \`bun run build\` from src/page-main.ts: not to edit
/** The page's script, \`isard\` and its entry points imported from the page's import map */
export const PAGE_SCRIPT = ${JSON.stringify(await bundle.text())};
/** The version of isard the page loads by default */
export const ISARD_VERSION = ${JSON.stringify(version)};
`;

/** The names of isard's methods and functions, from its built declarations (`bun run build` at the root first): what an
 * `IsardObject` of the app may call, typed without isard's own types (the package does not depend on isard) */
const dist = join(root, '../typescript/dist');

if (!existsSync(dist)) throw new Error('no packages/typescript/dist: run `bun run build` at the root first');

const names = new Set<string>(['at']);

/** The bindings of the modules isard's own functions wrap (`geodesy.api.ts`, the grids' layers): their classes are
 * isard's insides, not its API */
const INSIDES = new Set([
  'wasm/isard_geodesy.d.ts',
  'wasm/isard_geodesy_texts.d.ts',
  'wasm/isard_coordinate_grids.d.ts',
  'wasm/isard_map.d.ts',
  'wasm/isard_imagery.d.ts',
  'wasm/isard_defense.d.ts',
  'wasm/isard_panoramax.d.ts',
  'wasm/isard_reprojection.d.ts',
]);

for (const file of [...new Bun.Glob('**/*.d.ts').scanSync(dist)].filter((path) => !INSIDES.has(path))) {
  readFileSync(join(dist, file), 'utf8')
    .split('\n')
    .forEach((line) => {
      const method = /^\s+(?:static\s+)?(?:readonly\s+)?([a-z][A-Za-z0-9]*)\??(?:<[^(]*>)?\(/.exec(line)?.[1];
      const fn = /^export declare (?:const|function) ([a-z][A-Za-z0-9]*)/.exec(line)?.[1];

      [method, fn].forEach((name) => {
        if (name) names.add(name);
      });
    });
}

const methods = `// Made by \`bun run build\` from isard's declarations: not to edit
/** The names of isard's methods and functions (and \`at\`, an array's), for the handles of the app's calls */
export const METHODS = ${JSON.stringify([...names].sort(), null, 2).replaceAll('"', "'")} as const;
`;
const methodsPath = join(root, 'src/methods.ts');

if (process.argv.includes('--check')) {
  if (readFileSync(out, 'utf8') !== text || readFileSync(methodsPath, 'utf8') !== methods) {
    console.error(
      'src/page-script.ts or src/methods.ts is not the one the sources make: run `bun run build` in packages/react-native',
    );
    process.exit(1);
  }
} else {
  writeFileSync(out, text);
  writeFileSync(methodsPath, methods);
}
