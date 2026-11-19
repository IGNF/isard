/**
 * Builds everything: the Rust engine to WebAssembly (cargo: through WebGPU, and its WebGL2 fallback) and the workers'
 * modules (point clouds, 3D Tiles, tessellation, grids, geodesy), their JavaScript bindings (wasm-bindgen), a size and speed pass (wasm-opt), then the `isard` package (packages/typescript/dist: module, workers, type declarations), the
 * demo, the viewer and the examples (bundled together from the package sources). `--bench` also bundles the benchmark (iTowns, three.js, MapLibre).
 */
import { copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { dirname, join } from 'node:path';
import { $ } from 'bun';
import { checkSizes } from './size.ts';

const root = join(import.meta.dir, '..');
const bin = join(process.env.CARGO_HOME ?? join(homedir(), '.cargo'), 'bin');
process.env.PATH = `${bin}:${process.env.PATH ?? ''}`;
$.cwd(root);

const pkg = 'packages/typescript';
const bindings = `${pkg}/src/wasm`;
// The engine: through WebGPU, and wgpu's WebGL2 fallback where a device has none
const webgpuWasm = `${bindings}/isard_webgpu_bg.wasm`;
const webgl2Wasm = `${bindings}/isard_webgl2_bg.wasm`;
const pointsWasm = `${bindings}/isard_points_bg.wasm`;
const potreeWasm = `${bindings}/isard_potree_bg.wasm`;
const tiles3dWasm = `${bindings}/isard_tiles3d_bg.wasm`;
const sogWasm = `${bindings}/isard_sog_bg.wasm`;
const tessWasm = `${bindings}/isard_tess_bg.wasm`;
const gridWasm = `${bindings}/isard_grid_bg.wasm`;
const geodesyWasm = `${bindings}/isard_geodesy_bg.wasm`;

// The bindings generator must be the version of the wasm-bindgen crate (Cargo.lock), or the module does not load
const locked = /name = "wasm-bindgen"\nversion = "([^"]+)"/.exec(readFileSync(join(root, 'Cargo.lock'), 'utf8'))?.[1];
const installed = /wasm-bindgen ([\d.]+)/.exec(await $`wasm-bindgen --version`.nothrow().text())?.[1];
if (!installed || installed !== locked) {
  console.error(
    `wasm-bindgen ${installed ?? 'not found'}, the engine needs ${locked}: cargo install wasm-bindgen-cli --version ${locked} --locked`,
  );
  process.exit(1);
}

// PROFILE=1: a build to profile, not to ship: the engines keep their functions' names (a profile of the browser names
// them), the sizes not checked
const profile = Boolean(process.env.PROFILE);
// The engine twice: through WebGPU, and with wgpu's WebGL2 fallback (a module of its own, much larger; without wgpu's
// WebGPU backend, which it never uses). The same output file: built and bound in turn
const gpuTarget = 'target/wasm32-unknown-unknown/release/isard_wgpu.wasm';
await $`cargo build -p isard-wgpu --target wasm32-unknown-unknown --release`;
await $`wasm-bindgen --target web --out-dir ${bindings} --out-name isard_webgpu ${gpuTarget}`;
await $`cargo build -p isard-wgpu --target wasm32-unknown-unknown --release --no-default-features --features webgl`;
await $`wasm-bindgen --target web --out-dir ${bindings} --out-name isard_webgl2 ${gpuTarget}`;
// The point cloud module: the LAZ decoder of COPC chunks, loaded by the decoding workers with the first point cloud
// (the engines do not hold it)
await $`cargo build -p isard-pointcloud --target wasm32-unknown-unknown --release --features module`;
await $`wasm-bindgen --target web --out-dir ${bindings} --out-name isard_points target/wasm32-unknown-unknown/release/isard_pointcloud.wasm`;
// The Potree module: the point cloud module with Brotli, for Potree 2.0's BROTLI nodes, loaded by the decoding workers
// with the first of them only (Brotli's dictionary would weigh on every point cloud)
await $`cargo build -p isard-pointcloud --target wasm32-unknown-unknown --release --features module,brotli`;
await $`wasm-bindgen --target web --out-dir ${bindings} --out-name isard_potree target/wasm32-unknown-unknown/release/isard_pointcloud.wasm`;
// The 3D Tiles module: a tile's content decoded for the GPU in the decoding workers, loaded with the first tile (the
// engines do not hold its entry points)
await $`cargo build -p isard-tiles3d --target wasm32-unknown-unknown --release --features module`;
await $`wasm-bindgen --target web --out-dir ${bindings} --out-name isard_tiles3d target/wasm32-unknown-unknown/release/isard_tiles3d.wasm`;
// The SOG module: the 3D Tiles module with SOG splats' WebP images decoded (`addSplats`), loaded by the decoding workers
// with the first SOG file only (its WebP decoder left out of the 3D Tiles module)
await $`cargo build -p isard-tiles3d --target wasm32-unknown-unknown --release --features module,sog`;
await $`wasm-bindgen --target web --out-dir ${bindings} --out-name isard_sog target/wasm32-unknown-unknown/release/isard_tiles3d.wasm`;
// The tessellation module: the vector tiles made ready for the GPU in the basemap workers (`vectors()`), loaded with
// the first tile of geometry
await $`cargo build -p isard-core --target wasm32-unknown-unknown --release --features module`;
await $`wasm-bindgen --target web --out-dir ${bindings} --out-name isard_tess target/wasm32-unknown-unknown/release/isard_core.wasm`;
// The grid module: GRIB2 and NetCDF files read into grids (a model's wind) by the decoding workers, loaded with the first
// one
await $`cargo build -p isard-grid --target wasm32-unknown-unknown --release --features module`;
await $`wasm-bindgen --target web --out-dir ${bindings} --out-name isard_grid target/wasm32-unknown-unknown/release/isard_grid.wasm`;
// The geodesy module: the built-in CRSs of the SDK (`geodesy/crs.ts`) on crates/geodesy, the engine's projections;
// embedded in the package as base64 (below) and compiled at its import, its calls synchronous
await $`cargo build -p isard-geodesy --target wasm32-unknown-unknown --release --features module`;
await $`wasm-bindgen --target web --out-dir ${bindings} --out-name isard_geodesy target/wasm32-unknown-unknown/release/isard_geodesy.wasm`;
// Size and speed pass (binaryen, a dev dependency, run by Bun): about a third smaller, without the debug sections
const features = [
  '--enable-bulk-memory',
  '--enable-nontrapping-float-to-int',
  '--enable-sign-ext',
  '--enable-mutable-globals',
];
const strip = profile ? ['-g'] : ['--strip-debug', '--strip-producers'];
const wasmOpt = join(root, 'node_modules/.bin/wasm-opt');
await Promise.all(
  [webgpuWasm, webgl2Wasm, pointsWasm, potreeWasm, tiles3dWasm, sogWasm, tessWasm, gridWasm, geodesyWasm].map(
    (file) => $`bun --bun ${wasmOpt} -O3 ${features} ${strip} ${file} -o ${file}`,
  ),
);
// The geodesy module's bytes as a module of the package (`geodesy/module.ts` imports it): no file to fetch at the import
writeFileSync(
  join(root, bindings, 'isard_geodesy_wasm.js'),
  `/** The geodesy module (crates/geodesy, isard_geodesy_bg.wasm) in base64, made by scripts/build.ts */\nexport default '${readFileSync(join(root, geodesyWasm)).toString('base64')}';\n`,
);
writeFileSync(
  join(root, bindings, 'isard_geodesy_wasm.d.ts'),
  "/** The geodesy module in base64; undefined in a worker, which gets the page's compiled module */\ndeclare const wasm: string | undefined;\nexport default wasm;\n",
);

/** The workers' bundles without the geodesy module's bytes: the page sends them its compiled module (`loadGeodesy`) */
const withoutGeodesyBytes: Bun.BunPlugin = {
  name: 'without-geodesy-bytes',
  setup: (build) => {
    build.onResolve({ filter: /isard_geodesy_wasm\.js$/ }, () => ({ path: 'geodesy-bytes', namespace: 'stub' }));
    build.onLoad({ filter: /.*/, namespace: 'stub' }, () => ({ contents: 'export default undefined;', loader: 'js' }));
  },
};

/** Bundles entry points with the workers next to them (they are loaded by URL, relative to the bundle). The output
 * folder is emptied first: files of an older build (renamed since) would ship. `split`: the entry points share the
 * chunks of their common code (the package), loaded once by the browser for all of them. */
const bundle = async (entries: string[], outdir: string, options: { split?: boolean; empty?: boolean } = {}) => {
  const { split = false, empty = true } = options;

  if (empty) rmSync(join(root, outdir), { recursive: true, force: true });

  const common = {
    target: 'browser',
    format: 'esm',
    minify: true,
    sourcemap: 'linked',
    conditions: ['isard-source'],
  } satisfies Partial<Bun.BuildConfig>;
  const workers = [join(root, pkg, 'src/workers/decoder.worker.ts'), join(root, pkg, 'src/workers/basemap.worker.ts')];
  // Workers on their own (a worker cannot share the page's chunks, nor needs the geodesy module's bytes), entry points
  // split or not
  const builds = [
    Bun.build({
      ...common,
      entrypoints: workers,
      outdir: join(root, outdir),
      naming: '[name].[ext]',
      plugins: [withoutGeodesyBytes],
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
  copyFileSync(join(root, webgpuWasm), join(root, outdir, 'isard_webgpu_bg.wasm'));
  copyFileSync(join(root, webgl2Wasm), join(root, outdir, 'isard_webgl2_bg.wasm'));
  copyFileSync(join(root, pointsWasm), join(root, outdir, 'isard_points_bg.wasm'));
  copyFileSync(join(root, potreeWasm), join(root, outdir, 'isard_potree_bg.wasm'));
  copyFileSync(join(root, tiles3dWasm), join(root, outdir, 'isard_tiles3d_bg.wasm'));
  copyFileSync(join(root, sogWasm), join(root, outdir, 'isard_sog_bg.wasm'));
  copyFileSync(join(root, tessWasm), join(root, outdir, 'isard_tess_bg.wasm'));
  copyFileSync(join(root, gridWasm), join(root, outdir, 'isard_grid_bg.wasm'));
};

/**
 * React Native's examples on the web (examples/react-native): `react-native` taken as React Native for Web, the
 * package `isard-react-native` as its web entry (the map's page in an iframe, isard loaded by that page). Built once
 * the examples' folder is made (that build empties it)
 */
const buildNativeExamples = async (): Promise<void> => {
  const web = Bun.resolveSync('react-native-web', join(root, 'examples'));
  const plugin: Bun.BunPlugin = {
    name: 'react-native-web',
    setup: (build) => {
      build.onResolve({ filter: /^react-native$/ }, () => ({ path: web }));
      build.onResolve({ filter: /^isard-react-native$/ }, () => ({
        path: join(root, 'packages/react-native/src/index.web.ts'),
      }));
      // The device's location: the browser's, as Expo's web module gives it
      build.onResolve({ filter: /^expo-location$/ }, () => ({
        path: join(root, 'examples/react-native/expo-location.web.ts'),
      }));
    },
  };
  const result = await Bun.build({
    target: 'browser',
    format: 'esm',
    minify: true,
    sourcemap: 'linked',
    entrypoints: [...new Bun.Glob('examples/react-native/*/main.tsx').scanSync(root)].map((entry) => join(root, entry)),
    outdir: join(root, 'examples/dist/react-native'),
    root: join(root, 'examples/react-native'),
    naming: '[dir]/[name].[ext]',
    define: { 'process.env.NODE_ENV': '"production"' },
    plugins: [plugin],
  });

  if (!result.success) throw new AggregateError(result.logs, "bundling React Native's examples failed");
};

/** The package: its modules as they are (an application's bundler keeps what it uses), the engine's bindings, the
 * workers bundled (loaded by URL, they must stand alone) and the engine next to them */
const buildPackage = async (): Promise<void> => {
  const dist = join(root, pkg, 'dist');

  rmSync(dist, { recursive: true, force: true });
  await $`bunx tsc -p ${pkg}/tsconfig.build.json`;
  mkdirSync(join(dist, 'wasm'), { recursive: true });
  [
    'isard_webgpu',
    'isard_webgl2',
    'isard_points',
    'isard_potree',
    'isard_tiles3d',
    'isard_sog',
    'isard_tess',
    'isard_grid',
    'isard_geodesy',
    'isard_geodesy_wasm',
  ].forEach((name) => {
    copyFileSync(join(root, bindings, `${name}.js`), join(dist, `wasm/${name}.js`));

    // Without `Symbol.dispose` (ES2025 lib), which fails the type check of applications on an older lib
    const declarations = readFileSync(join(root, bindings, `${name}.d.ts`), 'utf8');

    writeFileSync(join(dist, `wasm/${name}.d.ts`), declarations.replace(/^\s*\[Symbol\.dispose\]\(\): void;\n/gm, ''));
  });
  // After tsc: the workers it emitted module by module (imported for their types) are replaced, the modules of the
  // basemap worker (in the bundle) leaving their declarations alone
  await bundle([], `${pkg}/dist`, { empty: false });

  // The basemap workers' jobs, each in its trade's `worker/` folder, and what they share
  ['decoding/basemap', 'cartography/worker', 'city/worker', 'weather/worker'].forEach((folder) => {
    const workerModules = join(dist, folder);

    if (!existsSync(workerModules)) return;

    readdirSync(workerModules)
      .filter((name) => /\.js(\.map)?$/.test(name))
      .forEach((name) => {
        rmSync(join(workerModules, name));
      });
  });
};

/** The viewer (apps/viewer): a folder that stands alone, its page, module, workers and engines side by side, every URL
 * relative (served under any path: the local server, the QGIS plugin, a webview); not in the npm package */
const buildViewer = async (): Promise<void> => {
  await bundle(['apps/viewer/src/main.ts'], 'apps/viewer/dist');
  copyFileSync(join(root, 'apps/viewer/index.html'), join(root, 'apps/viewer/dist/index.html'));
};

const bundles: Promise<void>[] = [
  buildPackage(),
  bundle(['apps/demo/src/main.ts'], 'apps/demo/dist'),
  buildViewer(),
  // The examples together: each page loads its own entry, the package's code and the engine once for all of them
  bundle(
    ['examples/*/main.ts', 'examples/react/*/main.tsx', 'examples/element/*/main.ts'].flatMap((pattern) => [
      ...new Bun.Glob(pattern).scanSync(root),
    ]),
    'examples/dist',
    { split: true },
  ).then(buildNativeExamples),
];
if (process.argv.includes('--bench')) {
  const pages = ['runner', 'itowns', 'isard', 'tiles-renderer', 'maplibre', 'features'].map(
    (page) => `apps/bench/src/${page}.ts`,
  );

  bundles.push(
    bundle(pages, 'apps/bench/dist').then(() => {
      // MapLibre's worker, a module of its own it loads from beside its bundle
      const maplibre = dirname(Bun.resolveSync('maplibre-gl', join(root, 'apps/bench')));

      copyFileSync(join(maplibre, 'maplibre-gl-worker.mjs'), join(root, 'apps/bench/dist/maplibre-gl-worker.mjs'));
    }),
  );
}
await Promise.all(bundles);

// The JSON Schema of a map's description, into the package (scripts/schema.ts)
await $`bun scripts/schema.ts`;

// What the package ships, gzipped, against its budgets (scripts/size.ts): over one, the build fails
if (profile) console.log('PROFILE: the engines keep their names, sizes not checked');
else if (!checkSizes()) process.exit(1);
