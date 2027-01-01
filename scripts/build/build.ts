/**
 * Builds everything, in three stages:
 *
 * 1. The WebAssembly modules, listed in scripts/build/modules.ts: the Rust engine and the modules loaded apart, each
 *    compiled by Cargo, bound by wasm-bindgen and made smaller by wasm-opt.
 * 2. The bundles, at once: the `isard` package (packages/typescript/dist: module, workers, type declarations), the
 *    demo, the viewer and the examples (bundled together from the package sources); the benchmark too with `--bench`
 *    (iTowns, three.js, MapLibre, CesiumJS, Horizon).
 * 3. The map description's JSON Schema (scripts/build/api/schema.ts), then the package's sizes against their budgets
 *    (scripts/build/size.ts): over one, the build fails; and the bundle of `GeoMap` alone without the embedded modules
 *    it does not use (scripts/build/unused-modules.ts).
 *
 *   bun run build              everything
 *   bun run build:bench        and the benchmark's pages
 *   PROFILE=1 bun run build    the engines keeping their functions' names, for a profile; sizes not checked
 *
 * `--quick` is `bun run dev`'s (scripts/dev/dev.ts): the modules whose code changed, without wasm-opt, the demo and the
 * examples; with `--bundles`, no module at all. Never what ships (scripts/build/quick.ts).
 *
 * Reading the output: a `── <module>: <when it is loaded>` line before each module's Cargo output, then the sizes' table
 * (scripts/build/size.ts says how to read it).
 */
import { copyFileSync, cpSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { dirname, join, relative } from 'node:path';
import { $ } from 'bun';
import { crateOf, fileOf, isEmbedded, loadedOf, MODULES } from './modules.ts';
import { type Bound, forgetQuickBuild, hasQuickBuild, readBound, writeBound } from './quick.ts';
import { checkSizes } from './size.ts';
import { checkUnusedModules } from './unused-modules.ts';

const pkg = 'packages/typescript';
const bindings = `${pkg}/src/generated/wasm`;

const root = join(import.meta.dir, '../..');
const bin = join(process.env.CARGO_HOME ?? join(homedir(), '.cargo'), 'bin');
process.env.PATH = `${bin}:${process.env.PATH ?? ''}`;
$.cwd(root);

const wasmOf = (name: string) => `${bindings}/${name}_bg.wasm`;

// PROFILE=1: a build to profile, not to ship: the engines keep their functions' names (a profile of the browser names
// them), the sizes not checked
const profile = Boolean(process.env.PROFILE);
// `--quick`: `bun run dev`'s build, not to ship either (`quick.ts`); `--bundles`: no Rust changed since the last one
const quick = process.argv.includes('--quick');
const bundlesOnly = quick && process.argv.includes('--bundles');

/** The modules compiled, bound and optimized; by a quick build, those whose code changed, without wasm-opt */
const buildModules = async (): Promise<void> => {
  // A module without its row, or a file not written again from the rows, said before anything is compiled
  await $`bun scripts/lint/wasm-modules.ts`;
  // The bindings made from the Rust declarations first (wasm-facade, `wasm-facade.toml`): not in git, the rest builds
  // on them
  await $`bun run api`;

  // The bindings generator must be the version of the wasm-bindgen crate (Cargo.lock), or the module does not load
  const locked = /name = "wasm-bindgen"\nversion = "([^"]+)"/.exec(readFileSync(join(root, 'Cargo.lock'), 'utf8'))?.[1];
  const installed = /wasm-bindgen ([\d.]+)/.exec(await $`wasm-bindgen --version`.nothrow().text())?.[1];

  if (!installed || installed !== locked) {
    console.error(
      `wasm-bindgen ${installed ?? 'not found'}, the engine needs ${locked}: cargo install wasm-bindgen-cli --version ${locked} --locked`,
    );
    process.exit(1);
  }

  // Size and speed pass (binaryen, a dev dependency, run by Bun): about a third smaller, without the debug sections
  const features = [
    '--enable-bulk-memory',
    '--enable-nontrapping-float-to-int',
    '--enable-sign-ext',
    '--enable-mutable-globals',
  ];
  const strip = profile ? ['-g'] : ['--strip-debug', '--strip-producers'];
  const wasmOpt = join(root, 'node_modules/.bin/wasm-opt');
  const optimized: Promise<unknown>[] = [];
  const cargoProfile = quick ? 'quick' : 'release';
  const bound: Bound = quick ? readBound() : {};

  mkdirSync(join(root, bindings), { recursive: true });
  writeBound(bound);

  for (const module of MODULES) {
    const { name, bindgen = [] } = module;
    const crate = crateOf(module);
    const compiled = join(root, `target/wasm32-unknown-unknown/${cargoProfile}/${crate.replaceAll('-', '_')}.wasm`);

    console.log(`── ${name}: ${loadedOf(module)}`);
    await $`cargo build -p ${crate} --target wasm32-unknown-unknown --profile ${cargoProfile}`;

    const hash = String(Bun.hash(readFileSync(compiled)));

    if (quick && bound[name] === hash) continue;

    await $`wasm-bindgen --target web ${bindgen} --out-dir ${bindings} --out-name ${name} ${compiled}`;

    if (quick) {
      bound[name] = hash;
      writeBound(bound);
    } else {
      // Not started yet: Bun runs a `$` command once it is awaited, so all of them run at once after the last module
      optimized.push($`bun --bun ${wasmOpt} -O3 ${features} ${strip} ${wasmOf(name)} -o ${wasmOf(name)}`);
    }
  }
  await Promise.all(optimized);
  // The embedded modules' bytes as modules of the package (`geodesy/module.ts`, `map/module.ts` import them): no file to
  // fetch
  MODULES.filter(isEmbedded).forEach(({ name }) => {
    writeFileSync(
      join(root, bindings, `${name}_wasm.js`),
      `/** ${name}_bg.wasm in base64, made by scripts/build/build.ts */\nexport default '${readFileSync(join(root, wasmOf(name))).toString('base64')}';\n`,
    );
    writeFileSync(
      join(root, bindings, `${name}_wasm.d.ts`),
      `/** ${name}_bg.wasm in base64; undefined in a worker's bundle */\ndeclare const wasm: string | undefined;\nexport default wasm;\n`,
    );
  });
};

if (!bundlesOnly) await buildModules();

/** The workers' bundles without the features module's bytes: the page sends them its compiled module
 * (`compiledFeaturesModule`) */
const withoutEmbeddedBytes: Bun.BunPlugin = {
  name: 'without-embedded-bytes',
  setup: (build) => {
    build.onResolve({ filter: /isard_features_wasm\.js$/ }, () => ({
      path: 'embedded-bytes',
      namespace: 'stub',
    }));
    build.onLoad({ filter: /.*/, namespace: 'stub' }, () => ({ contents: 'export default undefined;', loader: 'js' }));
  },
};

/** Bundles entry points with the workers next to them (they are loaded by URL, relative to the bundle). The output
 * folder is emptied first: files of an older build (renamed since) would ship. `split`: the entry points share the
 * chunks of their common code (the package), loaded once by the browser for all of them. `define`: names replaced by
 * their value in the code, as `Bun.build` takes them. */
const bundle = async (
  entries: string[],
  outdir: string,
  options: { split?: boolean; empty?: boolean; define?: Record<string, string> } = {},
) => {
  const { split, empty = true, define = {} } = options;

  // A quick build that fails leaves the last one served
  if (empty && !quick) rmSync(join(root, outdir), { recursive: true, force: true });

  const common = {
    target: 'browser',
    format: 'esm',
    minify: true,
    sourcemap: 'linked',
    conditions: ['isard-source'],
    define,
  } satisfies Partial<Bun.BuildConfig>;
  const workers = [join(root, pkg, 'src/workers/decoder.worker.ts'), join(root, pkg, 'src/workers/decoder.page.ts')];
  // Workers on their own (a worker cannot share the page's chunks), entry points
  // split or not; the decoding jobs for a page without workers beside them, loaded by URL when first needed
  const builds = [
    Bun.build({
      ...common,
      entrypoints: workers,
      outdir: join(root, outdir),
      naming: '[name].[ext]',
      plugins: [withoutEmbeddedBytes],
    }),
    ...(entries.length === 0
      ? []
      : [
          Bun.build({
            ...common,
            entrypoints: entries.map((entry) => join(root, entry)),
            outdir: join(root, outdir),
            ...(split
              ? {
                  root: join(root, outdir, '..'),
                  splitting: true,
                  naming: { entry: '[dir]/[name].[ext]', chunk: '[name]-[hash].[ext]' },
                }
              : { naming: '[name].[ext]' }),
          }),
        ]),
  ];
  const failed = (await Promise.all(builds)).find((result) => !result.success);

  if (failed) throw new AggregateError(failed.logs, `bundling ${entries.join(', ')} failed`);
  mkdirSync(join(root, outdir), { recursive: true });
  MODULES.filter((module) => !isEmbedded(module)).forEach((module) => {
    copyFileSync(join(root, wasmOf(module.name)), join(root, outdir, fileOf(module)));
  });
};

/** The modules of the package only the workers' bundles import (under `dist`, without their extension): tsc emits
 * them one by one with the rest, and nothing the page loads imports them */
const WORKER_ONLY_MODULES = ['decoding/task-runner', 'decoding/vector-tiles-module', 'decoding/compiled-by-layer'];

/** The files under `folder`, their paths from it */
const filesUnder = (folder: string): string[] =>
  readdirSync(folder, { recursive: true, withFileTypes: true })
    .filter((entry) => entry.isFile())
    .map((entry) => relative(folder, join(entry.parentPath, entry.name)));

/** What `packages/ui` and the map's package import of each other by its name, by its module in `dist` */
const OWN_ENTRIES: Record<string, string> = {
  isard: 'index.js',
  'isard/react': 'react/index.js',
  'isard/ui': 'ui/index.js',
};

/** Puts what tsc made of a package's sources (`compiled`) in `target`, a folder of `dist`. isard's own entries are
 * imported there by their path, not by their name: a page that loads the package from a CDN, without a bundler nor an
 * import map, cannot resolve `isard/ui`. The documentation comments (lines starting with `*`) keep the name */
const placeModules = (compiled: string, target: string, dist: string): void => {
  filesUnder(compiled).forEach((file) => {
    const [from, to] = [join(compiled, file), join(target, file)];
    const text = readFileSync(from, 'utf8');

    mkdirSync(dirname(to), { recursive: true });

    if (file.endsWith('.map')) {
      const map: { sources: string[] } = JSON.parse(text);
      const sources = map.sources.map((source) => relative(dirname(to), join(dirname(from), source)));

      writeFileSync(to, JSON.stringify({ ...map, sources }));

      return;
    }
    writeFileSync(
      to,
      text.replace(/^\s*\/?\*.*$|(from |import\()(['"])(isard(?:\/[a-z/]+)?)\2/gm, (whole, before, quote, name) => {
        const entry = OWN_ENTRIES[name];

        if (!entry) return whole;

        const path = relative(dirname(to), join(dist, entry));

        return `${before}${quote}${path.startsWith('.') ? path : `./${path}`}${quote}`;
      }),
    );
  });
};

/** The package: its modules as they are (an application's bundler keeps what it uses), the engine's bindings, the
 * workers bundled (loaded by URL, they must stand alone) and the engine next to them */
const buildPackage = async (): Promise<void> => {
  const dist = join(root, pkg, 'dist');

  rmSync(dist, { recursive: true, force: true });
  await $`bunx tsc -p ${pkg}/tsconfig.build.json`;

  // The map's sources and the widgets' (`packages/ui`), compiled together since each imports the other's types: the
  // widgets go in `dist/ui`
  const compiled = join(dist, '.tsc');

  placeModules(join(compiled, 'typescript/src'), dist, dist);
  placeModules(join(compiled, 'ui/src'), join(dist, 'ui'), dist);
  rmSync(compiled, { recursive: true });
  mkdirSync(join(dist, 'generated/wasm'), { recursive: true });
  MODULES.flatMap((module) => [module.name, ...(isEmbedded(module) ? [`${module.name}_wasm`] : [])]).forEach((name) => {
    copyFileSync(join(root, bindings, `${name}.js`), join(dist, `generated/wasm/${name}.js`));

    // Without `Symbol.dispose` (ES2025 lib), which fails the type check of applications on an older lib
    const declarations = readFileSync(join(root, bindings, `${name}.d.ts`), 'utf8');

    writeFileSync(
      join(dist, `generated/wasm/${name}.d.ts`),
      declarations.replace(/^\s*\[Symbol\.dispose\]\(\): void;\n/gm, ''),
    );
  });
  // After tsc: the workers it emitted module by module (imported for their types) are replaced by their bundles,
  // their modules leaving their declarations alone
  await bundle([], `${pkg}/dist`, { empty: false });

  // The workers' tasks, each in its trade's `worker/` folder
  ['cartography/worker', 'city/worker', 'lidar/worker', 'weather/worker'].forEach((folder) => {
    const workerModules = join(dist, folder);

    if (!existsSync(workerModules)) return;

    readdirSync(workerModules)
      .filter((name) => /\.js(\.map)?$/.test(name))
      .forEach((name) => {
        rmSync(join(workerModules, name));
      });
  });
  // And what only they import: the bundles carry it, no module of the page does
  WORKER_ONLY_MODULES.flatMap((module) => [`${module}.js`, `${module}.js.map`]).forEach((file) => {
    rmSync(join(dist, file), { force: true });
  });
};

/** The viewer (apps/viewer): a folder that stands alone, its page, module, workers and engines side by side, every URL
 * relative (served under any path: the local server, the QGIS plugin, a webview); not in the npm package */
const buildViewer = async (): Promise<void> => {
  await bundle(['apps/viewer/src/main.ts'], 'apps/viewer/dist');
  copyFileSync(join(root, 'apps/viewer/index.html'), join(root, 'apps/viewer/dist/index.html'));
};

const bundles: Promise<void>[] = [
  // Neither the package nor the viewer from a quick build: what ships is a whole build's
  ...(quick ? [] : [buildPackage(), buildViewer()]),
  bundle(['apps/demo/src/main.ts'], 'apps/demo/dist'),
  // The examples together: each page loads its own entry, the package's code and the engine once for all of them
  bundle(
    ['examples/*/main.ts', 'examples/react/*/main.tsx', 'examples/element/*/main.ts'].flatMap((pattern) => [
      ...new Bun.Glob(pattern).scanSync(root),
    ]),
    'examples/dist',
    { split: true },
  ),
];
if (process.argv.includes('--bench')) {
  const pages = ['runner', 'itowns', 'isard', 'tiles-renderer', 'maplibre', 'features', 'cesium', 'horizon'].map(
    (page) => `apps/bench/src/${page}.ts`,
  );

  // The package exports neither its version nor its package.json: read from the file installed, for its results' name
  const tilesRenderer = join(
    dirname(Bun.resolveSync('3d-tiles-renderer', join(root, 'apps/bench'))),
    '../package.json',
  );
  const { version } = JSON.parse(readFileSync(tilesRenderer, 'utf8'));

  bundles.push(
    bundle(pages, 'apps/bench/dist', { define: { TILES_RENDERER_VERSION: JSON.stringify(version) } }).then(() => {
      // MapLibre's worker, a module of its own it loads from beside its bundle
      const maplibre = dirname(Bun.resolveSync('maplibre-gl', join(root, 'apps/bench')));

      copyFileSync(join(maplibre, 'maplibre-gl-worker.mjs'), join(root, 'apps/bench/dist/maplibre-gl-worker.mjs'));
      // CesiumJS's build (its global, workers, assets and widgets' style), loaded by the page from beside the bundles
      const cesium = join(dirname(Bun.resolveSync('cesium/package.json', join(root, 'apps/bench'))), 'Build/Cesium');

      cpSync(cesium, join(root, 'apps/bench/dist/cesium'), { recursive: true });
      // Horizon's runtime, loaded again by its workers
      const horizon = join(
        dirname(Bun.resolveSync('@siradel-oss/horizon-core/package.json', join(root, 'apps/bench'))),
        'dist',
      );

      mkdirSync(join(root, 'apps/bench/dist/horizon'), { recursive: true });
      ['hrz_core.js', 'hrz_core.wasm'].forEach((file) => {
        copyFileSync(join(horizon, file), join(root, 'apps/bench/dist/horizon', file));
      });
    }),
  );
}
await Promise.all(bundles);

// The rest is of the package, which a quick build does not make
if (quick) process.exit(0);

// The benchmark's pages a quick build left hold its modules: not to be measured after this build, which did not make
// them again
if (hasQuickBuild() && !process.argv.includes('--bench')) {
  rmSync(join(root, 'apps/bench/dist'), { recursive: true, force: true });
}
forgetQuickBuild();

// The JSON Schema of a map's description, into the package (scripts/build/api/schema.ts)
await $`bun scripts/build/api/schema.ts`;

// What the package ships, gzipped, against its budgets (scripts/build/size.ts): over one, the build fails
if (profile) console.log('PROFILE: the engines keep their names, sizes not checked');
else if (!checkSizes()) process.exit(1);

// No embedded module in the bundle of an application that does not use it (scripts/build/unused-modules.ts)
if (!(await checkUnusedModules())) process.exit(1);
