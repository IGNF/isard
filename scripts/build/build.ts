/**
 * Builds everything, in three stages:
 *
 * 1. The WebAssembly modules (`MODULES`): the Rust engine (through WebGPU) and the workers' modules (point clouds,
 *    3D Tiles, tessellation, grids, geodesy), each compiled by Cargo, bound by wasm-bindgen and made smaller by
 *    wasm-opt.
 * 2. The bundles, at once: the `isard` package (packages/typescript/dist: module, workers, type declarations), the
 *    demo, the viewer and the examples (bundled together from the package sources); the benchmark too with `--bench`
 *    (iTowns, three.js, MapLibre).
 * 3. The map description's JSON Schema (scripts/build/api/schema.ts), then the package's sizes against their budgets
 *    (scripts/build/size.ts): over one, the build fails.
 *
 *   bun run build              everything
 *   bun run build:bench        and the benchmark's pages
 *   PROFILE=1 bun run build    the engines keeping their functions' names, for a profile; sizes not checked
 *
 * Reading the output: a `── <module>: <what it is>` line before each module's Cargo output, then the sizes' table
 * (scripts/build/size.ts says how to read it).
 */
import { copyFileSync, cpSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { dirname, join } from 'node:path';
import { $ } from 'bun';
import { checkSizes } from './size.ts';

const root = join(import.meta.dir, '../..');
const bin = join(process.env.CARGO_HOME ?? join(homedir(), '.cargo'), 'bin');
process.env.PATH = `${bin}:${process.env.PATH ?? ''}`;
$.cwd(root);

// The bindings made from the Rust declarations first (wasm-facade, `wasm-facade.toml`): not in git, the rest builds on them
await $`bun run api`;

const pkg = 'packages/typescript';
const bindings = `${pkg}/src/wasm`;
/**
 * The WebAssembly modules, built in this order: each a crate compiled for wasm32 with some features, its bindings
 * generated (wasm-bindgen) under its name in `bindings`, then made smaller and faster (wasm-opt). Some crates are built
 * more than once with other features, so each module is bound before the next is compiled (they share Cargo's output
 * file). `bindgen`: more options of wasm-bindgen for that module.
 */
const MODULES: { name: string; crate: string; cargo: string[]; bindgen?: string[]; why: string }[] = [
  { name: 'isard_webgpu', crate: 'isard_wgpu', cargo: ['-p', 'isard-wgpu'], why: 'the engine through WebGPU' },
  {
    name: 'isard_points',
    crate: 'isard_bindings_points',
    cargo: ['-p', 'isard-bindings-points'],
    why: 'the LAZ decoder of COPC chunks, loaded by the decoding workers with the first point cloud',
  },
  {
    name: 'isard_potree',
    crate: 'isard_bindings_potree',
    cargo: ['-p', 'isard-bindings-potree'],
    // Brotli's dictionary would weigh on every point cloud
    why: "the point cloud module with Brotli, for Potree 2.0's BROTLI nodes, loaded with the first of them only",
  },
  {
    name: 'isard_tiles3d',
    crate: 'isard_bindings_tiles3d',
    cargo: ['-p', 'isard-bindings-tiles3d'],
    why: "a 3D tile's content decoded for the GPU in the decoding workers, loaded with the first tile",
  },
  {
    name: 'isard_sog',
    crate: 'isard_bindings_sog',
    cargo: ['-p', 'isard-bindings-sog'],
    // Its WebP decoder left out of the 3D Tiles module
    why: "the 3D Tiles module with SOG splats' WebP images decoded (`addSplats`), loaded with the first SOG file",
  },
  {
    name: 'isard_draco',
    crate: 'isard_bindings_draco',
    cargo: ['-p', 'isard-bindings-draco'],
    why: "Draco geometry decoded (isard-graphic-engine's draco-core, through bindings/draco), in the decoding workers, with the first tile that has some",
  },
  {
    name: 'isard_ktx2',
    crate: 'isard_bindings_ktx2',
    cargo: ['-p', 'isard-bindings-ktx2'],
    why: "KTX2 images transcoded for the GPU (isard-graphic-engine's basisu, through bindings/ktx2), in the decoding workers, with the first KTX2 image",
  },
  {
    name: 'isard_collada',
    crate: 'isard_bindings_collada',
    cargo: ['-p', 'isard-bindings-collada'],
    why: "COLLADA models read (isard-graphic-engine's formats::collada and quick-xml, through bindings/collada), in the decoding workers, with the first COLLADA model",
  },
  {
    name: 'isard_ifc',
    crate: 'isard_bindings_ifc',
    cargo: ['-p', 'isard-bindings-ifc'],
    why: "IFC models' storeys, elements, properties and placement read (isard-layers' city::ifc, through bindings/ifc), their parts meshed by web-ifc put together, in the decoding workers, with the first IFC model",
  },
  {
    name: 'isard_vector_tiles',
    crate: 'isard_bindings_vector_tiles',
    cargo: ['-p', 'isard-bindings-vector-tiles'],
    // `__wbg_reset_state`: its instance made again with a fresh memory after a trap (`decoding/basemap/module.ts`).
    // wasm-bindgen's own way to start a module again after a panic or a trap, the one Cloudflare's Rust Workers use in
    // production: https://blog.cloudflare.com/making-rust-workers-reliable and
    // https://developers.cloudflare.com/changelog/post/2025-09-19-workers-rs-panic-recovery/. The flag was added by
    // https://github.com/wasm-bindgen/wasm-bindgen/pull/4644 and allowed for `--target web` by
    // https://github.com/wasm-bindgen/wasm-bindgen/pull/4909. "Experimental" means it may change between versions,
    // hence wasm-bindgen pinned (Cargo.toml): read its documentation again when raising it
    bindgen: ['--experimental-reset-state-function'],
    why: 'the vector tiles downloaded through the Fetch port (HTTP alone, the files of tiles read by the archives module) and read, and those of `vectors()` styled, cut and made ready for the GPU in one call (isard-layers and isard-system, through bindings/vector-tiles), in the basemap workers, with the first tile',
  },
  {
    name: 'isard_archives',
    crate: 'isard_bindings_archives',
    cargo: ['-p', 'isard-bindings-archives'],
    // Its instance made again with a fresh memory after a trap (`cartography/archives.ts`), as the vector tiles module's
    bindgen: ['--experimental-reset-state-function'],
    why: "the tiles of PMTiles archives and MBTiles files read in place (isard-layers' xyz::archive, through bindings/archives), in the page or a basemap worker, with the first of them",
  },
  {
    name: 'isard_grid',
    crate: 'isard_bindings_fields',
    cargo: ['-p', 'isard-bindings-fields'],
    why: "GRIB2 and NetCDF files read into grids (a model's wind: isard-layers' fields) and the wind through a city's streets (isard-analysis), through bindings/fields, by the decoding workers, with the first one",
  },
  {
    name: 'isard_coordinate_grids',
    crate: 'isard_bindings_coordinate_grids',
    cargo: ['-p', 'isard-bindings-coordinate-grids'],
    why: 'the MGRS grid and the CRS grids (`addMgrsGrid`, `addCrsGrid`) on crates/domain/layers, through bindings/coordinate-grids, fetched with the first grid',
  },
  {
    name: 'isard_geodesy',
    crate: 'isard_bindings_geodesy',
    cargo: ['-p', 'isard-bindings-geodesy'],
    // Embedded in the package as base64 (below), not a file next to the bundles
    why: "the SDK's CRSs (`geodesy/geodesy.api.ts`) on crates/domain/geodesy, through bindings/geodesy, compiled at the first CRS's conversion",
  },
  {
    name: 'isard_geodesy_texts',
    crate: 'isard_bindings_geodesy_texts',
    cargo: ['-p', 'isard-bindings-geodesy-texts'],
    // Embedded in the package as base64 (below), not a file next to the bundles
    why: 'MGRS, the .prj reading and the proj4 definitions of the SDK (`geodesy/geodesy.api.ts`) on crates/domain/geodesy, through bindings/geodesy-texts, compiled at their first call',
  },
  {
    name: 'isard_features',
    crate: 'isard_bindings_features',
    cargo: ['-p', 'isard-bindings-features'],
    // Embedded in the package as base64 (below), not a file next to the bundles
    why: "a GeoArrow table's geometry column read from its buffers (`addFills`, `addLines`, `addCircles` given a table) on crates/technique/data, through bindings/features, compiled with the first table",
  },
  {
    name: 'isard_map',
    crate: 'isard_bindings_map',
    cargo: ['-p', 'isard-bindings-map'],
    // Embedded in the package as base64 (below), not a file next to the bundles
    why: "the map kept across its engines (`MapModel`: the layers' drawing order, the clock, the sun), its series of steps and the sun's position (`map/clock.ts`, `map/module.api.ts`) on crates/domain/map, through bindings/map, compiled with the first map",
  },
  {
    name: 'isard_imagery',
    crate: 'isard_bindings_imagery',
    cargo: ['-p', 'isard-bindings-imagery'],
    // Embedded in the package as base64 (below), not a file next to the bundles
    why: "a drone video's KLV metadata and its cameras, the panoramas' walk (`imagery/module.api.ts`) on crates/domain/layers, through bindings/imagery, compiled at their first call",
  },
  {
    name: 'isard_panoramax',
    crate: 'isard_bindings_panoramax',
    cargo: ['-p', 'isard-bindings-panoramax'],
    // Embedded in the package as base64 (below), not a file next to the bundles
    why: "Panoramax's photos and sequences read from its STAC API through the page's fetch (`imagery/panoramax.api.ts`) on crates/domain/layers, through bindings/panoramax, compiled at the first Panoramax call",
  },
  {
    name: 'isard_defense',
    crate: 'isard_bindings_defense',
    cargo: ['-p', 'isard-bindings-defense'],
    // Embedded in the package as base64 (below), not a file next to the bundles
    why: "a military plan's tactical graphics (`defense/module.api.ts`) on crates/domain/layers, through bindings/defense, compiled at their first call",
  },
  {
    name: 'isard_reprojection',
    crate: 'isard_bindings_reprojection',
    cargo: ['-p', 'isard-bindings-reprojection'],
    // Embedded in the package as base64 (below), not a file next to the bundles
    why: "a raster in another grid planned into Web Mercator tiles (`cartography/grid.ts`) on crates/domain/layers' xyz::reprojection, through bindings/reprojection, compiled with the first raster of another grid",
  },
  {
    name: 'isard_services',
    crate: 'isard_bindings_services',
    cargo: ['-p', 'isard-bindings-services'],
    why: "the remote services' requests written and their answers read (geocoding, routes, altitudes, catalogs) on crates/domain/services, through bindings/services, fetched by the page with the first service asked or at idle beside a search box",
  },
];
/** The modules embedded in the package, never fetched: not copied next to the bundles */
const EMBEDDED = new Set([
  'isard_geodesy',
  'isard_geodesy_texts',
  'isard_features',
  'isard_map',
  'isard_imagery',
  'isard_panoramax',
  'isard_defense',
  'isard_reprojection',
]);
const wasmOf = (name: string) => `${bindings}/${name}_bg.wasm`;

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

for (const { name, crate, cargo, bindgen = [], why } of MODULES) {
  console.log(`── ${name}: ${why}`);
  await $`cargo build ${cargo} --target wasm32-unknown-unknown --release`;
  await $`wasm-bindgen --target web ${bindgen} --out-dir ${bindings} --out-name ${name} target/wasm32-unknown-unknown/release/${crate}.wasm`;
  // Its own file once bound: optimized while Cargo compiles the next
  optimized.push($`bun --bun ${wasmOpt} -O3 ${features} ${strip} ${wasmOf(name)} -o ${wasmOf(name)}`);
}
await Promise.all(optimized);
// The embedded modules' bytes as modules of the package (`geodesy/module.ts`, `map/module.ts` import them): no file to
// fetch
EMBEDDED.forEach((name) => {
  writeFileSync(
    join(root, bindings, `${name}_wasm.js`),
    `/** ${name}_bg.wasm in base64, made by scripts/build/build.ts */\nexport default '${readFileSync(join(root, wasmOf(name))).toString('base64')}';\n`,
  );
  writeFileSync(
    join(root, bindings, `${name}_wasm.d.ts`),
    `/** ${name}_bg.wasm in base64; undefined in a worker's bundle */\ndeclare const wasm: string | undefined;\nexport default wasm;\n`,
  );
});

/** The workers' bundles without the geodesy and features modules' bytes: the page sends them its compiled modules
 * (`loadGeodesy`, `compiledFeaturesModule`) */
const withoutEmbeddedBytes: Bun.BunPlugin = {
  name: 'without-embedded-bytes',
  setup: (build) => {
    build.onResolve({ filter: /isard_(geodesy(_texts)?|features)_wasm\.js$/ }, () => ({
      path: 'embedded-bytes',
      namespace: 'stub',
    }));
    build.onLoad({ filter: /.*/, namespace: 'stub' }, () => ({ contents: 'export default undefined;', loader: 'js' }));
  },
};

/** Bundles entry points with the workers next to them (they are loaded by URL, relative to the bundle). The output
 * folder is emptied first: files of an older build (renamed since) would ship. `split`: the entry points share the
 * chunks of their common code (the package), loaded once by the browser for all of them. */
const bundle = async (entries: string[], outdir: string, options: { split?: boolean; empty?: boolean } = {}) => {
  const { split, empty = true } = options;

  if (empty) rmSync(join(root, outdir), { recursive: true, force: true });

  const common = {
    target: 'browser',
    format: 'esm',
    minify: true,
    sourcemap: 'linked',
    conditions: ['isard-source'],
  } satisfies Partial<Bun.BuildConfig>;
  const workers = [
    join(root, pkg, 'src/workers/decoder.worker.ts'),
    join(root, pkg, 'src/workers/basemap.worker.ts'),
    join(root, pkg, 'src/workers/decoder.page.ts'),
  ];
  // Workers on their own (a worker cannot share the page's chunks, nor needs the geodesy module's bytes), entry points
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
  MODULES.filter(({ name }) => !EMBEDDED.has(name)).forEach(({ name }) => {
    copyFileSync(join(root, wasmOf(name)), join(root, outdir, `${name}_bg.wasm`));
  });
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
  [...MODULES.map(({ name }) => name), ...[...EMBEDDED].map((name) => `${name}_wasm`)].forEach((name) => {
    copyFileSync(join(root, bindings, `${name}.js`), join(dist, `wasm/${name}.js`));

    // Without `Symbol.dispose` (ES2025 lib), which fails the type check of applications on an older lib
    const declarations = readFileSync(join(root, bindings, `${name}.d.ts`), 'utf8');

    writeFileSync(join(dist, `wasm/${name}.d.ts`), declarations.replace(/^\s*\[Symbol\.dispose\]\(\): void;\n/gm, ''));
  });
  // After tsc: the workers it emitted module by module (imported for their types) are replaced, the modules of the
  // basemap worker (in the bundle) leaving their declarations alone, except the vector tiles module's loader
  // (`decoding/basemap/module.ts`), which the page imports too (the map, the archives): its emitted file ships
  await bundle([], `${pkg}/dist`, { empty: false });

  // The basemap workers' jobs, each in its trade's `worker/` folder, and what they share
  ['decoding/basemap', 'cartography/worker', 'city/worker'].forEach((folder) => {
    const workerModules = join(dist, folder);

    if (!existsSync(workerModules)) return;

    readdirSync(workerModules)
      .filter((name) => /\.js(\.map)?$/.test(name) && !/^module\.js(\.map)?$/.test(name))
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
  const pages = ['runner', 'itowns', 'isard', 'tiles-renderer', 'maplibre', 'features', 'cesium', 'horizon'].map(
    (page) => `apps/bench/src/${page}.ts`,
  );

  bundles.push(
    bundle(pages, 'apps/bench/dist').then(() => {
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

// The JSON Schema of a map's description, into the package (scripts/build/api/schema.ts)
await $`bun scripts/build/api/schema.ts`;

// What the package ships, gzipped, against its budgets (scripts/build/size.ts): over one, the build fails
if (profile) console.log('PROFILE: the engines keep their names, sizes not checked');
else if (!checkSizes()) process.exit(1);
