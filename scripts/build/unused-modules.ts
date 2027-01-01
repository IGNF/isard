/**
 * The wasm modules an application does not use stay out of its bundle, checked at the end of `bun run build` (so by the
 * checks too): `import { GeoMap }` alone is bundled and minified from the package, and the build fails if an embedded
 * module (its bytes in base64, `dist/generated/wasm/*_wasm.js`) enters that bundle without being one a map calls. A
 * bundler keeps a call made at a module's top level, and with it all the call is given: `embeddedModule` is marked
 * `@__PURE__` where it is called (`util/embedded-module.ts`).
 *
 *   bun scripts/build/unused-modules.ts        the last build checked again
 *
 * Reading the output: the bundle's gzipped size and the embedded modules it holds; `UNUSED MODULE` names the one that
 * should not be there.
 */
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

const dist = join(import.meta.dir, '../../packages/typescript/dist');

/** The embedded modules a map calls, whatever its options: its description may ask for each of their layers */
const CALLED_BY_A_MAP = ['isard_features', 'isard_geodesy', 'isard_geodesy_texts', 'isard_imagery', 'isard_map'];

/** `import { GeoMap }` bundled from the package, minified */
const bundleOfGeoMap = async (): Promise<string> => {
  const entry = join(dist, 'only-geomap.js');
  const { success, outputs, logs } = await Bun.build({
    entrypoints: [entry],
    files: { [entry]: "import { GeoMap } from './index.js';\nglobalThis.GeoMap = GeoMap;\n" },
    target: 'browser',
    format: 'esm',
    minify: true,
  });

  if (!success || !outputs[0]) throw new AggregateError(logs, 'bundling GeoMap alone failed');

  return outputs[0].text();
};

/** The bytes in base64 of an embedded module's file */
const embeddedBytes = (file: string): string => {
  const bytes = /export default '([^']+)'/.exec(readFileSync(join(dist, file), 'utf8'))?.[1];

  if (!bytes) throw new Error(`${file}: no embedded bytes`);

  return bytes;
};

/** Prints the embedded modules in the bundle of `GeoMap` alone; false if one is there that a map does not call */
export const checkUnusedModules = async (): Promise<boolean> => {
  const bundle = await bundleOfGeoMap();
  const held = [...new Bun.Glob('generated/wasm/*_wasm.js').scanSync(dist)]
    .filter((file) => bundle.includes(embeddedBytes(file)))
    .map((file) => file.replace(/^generated\/wasm\/(.*)_wasm\.js$/, '$1'))
    .sort();
  const unused = held.filter((name) => !CALLED_BY_A_MAP.includes(name));
  // A map always calls its own module: not found, the search looked for the wrong files
  if (!held.includes('isard_map')) throw new Error(`isard_map not found among the embedded modules of ${dist}`);

  const gzip = (Bun.gzipSync(Buffer.from(bundle), { level: 9 }).length / 1024).toFixed(1);

  console.log(`import { GeoMap } alone: ${gzip} KB gzipped, embedded modules: ${held.join(', ')}`);
  unused.forEach((name) => {
    console.error(`UNUSED MODULE ${name}: in the bundle of an application that only imports GeoMap`);
  });

  return unused.length === 0;
};

if (import.meta.main && !(await checkUnusedModules())) process.exit(1);
