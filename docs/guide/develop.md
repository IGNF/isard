# Develop and release

## Layout

The [architecture](../architecture) shows how the parts work together. The repository holds a Rust workspace (`Cargo.toml`: the crates) and a Bun workspace (`package.json`: the package,
the demo, the benchmark, the examples, these docs), side by side at the root, with their tools: `rustfmt.toml` for
Rust, `biome.json` (format and lint) and `tsconfig.base.json` for TypeScript.

```
crates/domain/geodesy/                 the domain computations: the bodies' ellipsoids (WGS 84, Moon, Mars), ECEF and east-north-up, the
                                French geoid, the built-in projections with their convergence and scale factor, attitudes to true
                                north; run by the engine and by the command line
legacy/crates/core/             the base (camera and its flat views, tile selection, draw list, polygons, styles) and the trades'
                                folders (cartography, city, networks, analysis, imagery); the vector tiles module of the basemap
                                workers (its `module` feature)
legacy/crates/scene/            the scene without a GPU: each layer's state and draw lists (a folder per trade), the frame's graph
legacy/crates/engine/           the map without a GPU: its camera's moves, its layers and their loading within budgets, its host
                                behind ports (a browser's, a native app's)
legacy/crates/renderers/wgpu/   the engine exported to JavaScript, on wgpu: the ground, the layers' page API (render/), picking,
                                the passes; built for the web through WebGPU, and natively
legacy/crates/renderers/metal/  the second renderer: the scene's lists on Metal without wgpu, compared with wgpu's pictures
legacy/crates/renderers/scenes/ the scenes both renderers' tests draw, written once: their data and how two pictures compare
legacy/crates/weather/          GRIB2 and classic NetCDF files read into grids (a model's wind): the grid module of the basemap
                                workers; the flow layers' particles
apps/tools/                     the native command line `isard`: data prepared before the map (GeoJSON and GeoTIFF reprojected,
                                heights, panorama attitudes), the projections checked against PROJ; each crate played on its own
                                (a file inspected, the tiles a camera chooses, a layer's draw list)
packages/typescript/            the npm package isard: GeoMap, layer handles, overlays, workers, isard/react
packages/react-native/          the npm package isard-react-native: the map in a React Native app's WebView (an iframe on the web)
packages/python/                the Python package isard-map (PyPI): the map as a Jupyter widget, the page of isard-react-native
                                in it (js/widget.ts, bundled into src/isard_map/static/widget.js)
apps/demo/                      the demo; apps/bench/: isard, iTowns and 3DTilesRendererJS on the same scenario; apps/viewer/: the
                                viewer of local files and its bridge (bun scripts/dev/viewer.ts serves it); apps/mobile/: the Expo app
                                of the examples on a phone; apps/native/: isard-native, the map in a native window through wgpu
                                or on Metal ([The native app](./native))
examples/                       one page per example, as an application would write it; examples/react/: the same in React;
                                examples/react-native/: React Native apps, run on React Native for Web; examples/python/: the
                                examples the notebook widget can draw, in Python
docs/                           this site (VitePress)
scripts/                        build (and its size budget), dev server, release
```

### The package's sources

Cut by trade, with a base every trade uses ([the rules and the table of the trades](../contribute/domain)):

```
packages/typescript/src/
  index.ts, formats.ts, projections.ts, geoplateforme.ts, military.ts, element.ts, three.ts   the entry points
  map.ts, settings.ts, types.ts                            GeoMap, its options and public types
  engine-loader.ts                                         the engines and workers loaded (assetsUrl), at the root:
                                                           their URLs are next to it in dist and in bundles
  geodesy/      the CRSs, UTM and MGRS (geodesy.api.ts, generated from bindings/geodesy by `bun run api`: the class Crs,
                getCrs, registerCrs, gridNorth over the geodesy module, module.ts), a WKT's CRS (wkt.ts, crsOfWkt)
  data/         the features and their layers (features.ts: fills, lines, circles, under features.api.ts generated from
                isard_layers::feature_layers::api; files.api.ts, a file's options, read by the workers too), GeoJSON
                in columns and GeoArrow, the formats: Shapefile, KML, GPX, CSV, TopoJSON, WKB, MVT, XML, zip, SQLite; a WFS followed
  networks/     the network layers
  relief/       the relief's tiles (terrain.ts), several reliefs composed, DTED, ground shaders
  weather/      a model's GRIB2 and NetCDF files read into grids (the grid module, loaded by the basemap workers),
                the flow layers
  lidar/        point clouds (COPC, EPT, Potree, VPC), splats
  city/         extrusions and roofs, 3D Tiles, models (glTF, COLLADA, IFC), trees (where they grow: woods.ts; what
                the workers place: placed.ts; meshes/: the trees' and the street furniture's meshes made in the page),
                volumes, a tileset's coverage
  cartography/  basemaps, raster layers and their sources (WMTS, TMS, COG and TIFF, NITF, PMTiles, MBTiles,
                GeoPackage, OGC API), rasters reprojected (grid.ts, resample.ts) and vector tiles regridded, vector
                tiles (vectortiles.ts and vectortiles/, companions.ts; the API of vectors.api.ts, from
                `isard_layers::vector_tiles::api`, and the styles of vectortiles/styles.api.ts, from
                `crates/domain/layers/data/vector-styles.json`), labels (symbols, glyphs, icons, their
                atlases), the Géoplateforme, the CRS and MGRS grids drawn
  imagery/      panoramas, photos, Panoramax, videos and their KLV, images projected
  defense/      military symbols, tactical graphics (isard/military)
  analysis/     lines of sight, viewsheds, the clipping volume
  map/          GeoMap's parts: the layers' order, overlays and controls, frame loop, hover picking, engines,
                the basemap workers' pool, the canvas, credits, the description of a map, effects, immersive sessions. The page's `MapModel`
                (bindings/map) keeps the layers' order, the clock and the sun across its engines; `clock.ts` is only
                the frame glue over it; `description-state.ts` brings the map to another description (`setSpec`)
  layers/       the layers' base (layers.ts), custom and shader layers
  style/        MapLibre's style expressions the page and the workers' jobs evaluate (vectorstyle.ts; those of
                vectors() in Rust, isard-layers::maplibre_style), the feature layers' style floats
  decoding/     the 3D Tiles decoding workers: their pool (the tile loader), their protocol, the Draco and KTX2 modules' loading; basemap/:
                what the basemap workers' jobs share (their messages, protocol.ts; their state, the geometry)
  ui/           markers, popups, panels, controls, their CSS, the mouse, touch and keys
  util/         geodesy on the page (geo.ts), colors, math, requests (the page's headers: requests.ts; those that
                fail: fetch.ts), glTF binaries, GeoJSON's types, guards of outside data, byte reading, the sun,
                animations, an LRU
  bind/         what the framework bindings share, free of any framework: a layer's changes, their order
  react/        isard/react: the components and hooks
  workers/      the two workers' entry points (bundled on their own); their jobs in each trade's worker/ folder
  wasm/         the engines' bindings (generated by the build)
packages/typescript/test/ the same folders, a test per module mostly; shared/: the fakes of the engine and the DOM,
                the map's harness, the writers of test files (MVT, NITF, PMTiles) and the fixtures
packages/typescript/vite.js the Vite plugin (isard/vite)
```

`crates/domain/geodesy`, `legacy/crates/core`, `legacy/crates/scene` and `legacy/crates/weather` have no GPU and no I/O: tested natively (the raster cache,
the 3D Tiles state, the styles, the labels' placement are there); `legacy/crates/engine` has no GPU (its host behind ports, a
browser's or a native app's); `legacy/crates/renderers/wgpu` is built for WebAssembly and natively, `legacy/crates/renderers/metal`
natively on Apple's systems. The package's pure
modules (MVT, style expressions, colors, glyphs) are tested by `bun test`.

## Commands

Requires Rust (the version of `rust-toolchain.toml`, which rustup installs with its components and the
`wasm32-unknown-unknown` target), `wasm-bindgen-cli` at the version of the `wasm-bindgen` crate in `Cargo.lock` (the
build stops with the command to install it otherwise), and Bun.

```sh
bun install
bun run dev          # builds, then serves the demo on :5180, the benchmark on /bench/, the examples on /examples/
bun run build        # the engine, the package, the demo and the examples; build:bench adds the benchmark
bun run test         # Rust tests, then the package's (bun test)
bun run test:tools     # the command line built natively and run on a GeoTIFF (apps/tools)
bun run lint         # Biome, rustfmt, clippy pedantic (native and wasm, every feature), warnings as errors; the
                     # crates' layout, the docs' paths and sizes
bun run typecheck    # strict TypeScript
bun run docs:dev     # this site, with the examples live and the API reference generated
bun run docs:check   # the API reference: every type a public signature uses is exported
bun run docs:site    # after build: the site built as once merged (each page compiles)
bun run docs:calls   # after build: what each example loads and calls, for its page (docs/examples/calls.json)
```

The checks run on every push and pull request; the site is deployed once they pass on `main`.

The command line runs the map's domain computations on files, before the map
([Data prepared before the map](./prepare)):

```sh
cargo run --release -p isard-tools -- reproject parcels.geojson parcels-wgs84.geojson
cargo run --release -p isard-tools -- proj-check       # the projections' reference points made again with PROJ
```

It plays each crate on its own too, without the map nor a GPU, on the repository's fixtures:

```sh
cargo run -q -p isard-tools -- inspect examples/wind/gfs-wind-10m.grib2       # isard-weather: each grid
cargo run -q -p isard-tools -- inspect crates/domain/layers/data/tiles3d/lille_L11_00.b3dm  # isard-layers: the tile decoded
cargo run -q -p isard-tools -- inspect crates/domain/layers/data/lidar/paris_header.bin \
  --page crates/domain/layers/data/lidar/paris_page.bin --chunk crates/domain/layers/data/lidar/paris_4-4-10-1.laz  # isard-layers: COPC
cargo run -q -p isard-tools -- tiles --zoom 15 --pitch 60     # isard-core: the tiles the camera chooses
cargo run -q -p isard-tools -- draws                          # isard-scene: the draw lists, the frame's passes
```

## A layer from end to end

A layer crosses four parts, the same way each time; `addCircles` as an example:

1. **The API**: `GeoMap.addCircles` (`packages/typescript/src/map.ts`) makes a `CircleLayer`
   (`packages/typescript/src/data/features.ts`), the handle the page keeps: it reads the GeoJSON, turns the options into
   the engine's numbers (`circleStyle`), and calls the engine.
2. **The bindings**: the engine's methods are Rust functions exported by `#[wasm_bindgen]`, under their JavaScript name
   (`#[wasm_bindgen(js_name = addCircles)]` in `legacy/crates/renderers/wgpu/src/render/layers/features/circles.rs`); the build makes
   their TypeScript types (`packages/typescript/src/wasm/isard_webgpu.d.ts`).
3. **The engine**: the layer itself, its state and draw list without a GPU (`CircleLayer` in
   `crates/domain/layers/src/feature_layers/circles.rs`, re-exported by `render/layers/features/circles.rs`), drawn each frame among the
   others (`engine/frame.rs`) by wgpu or Metal, its WGSL in the core, one source for every renderer (`crates/technique/graphic-engine/src/shaders/layers/features/circles.wgsl`). What does not need the GPU (geometry,
   tile selection, label placement) lives in `legacy/crates/core`, the domain computations (projections, the geoid, the
   convergence) in `crates/domain/geodesy`, tested natively (`cargo test`).
4. **The example and the docs**: the example in its five versions, its page in `docs/` and its entry in
   `docs/examples/catalog.ts` (below), the method in `docs/api.md`.

The engine is built for the web through WebGPU, and natively through Vulkan, Metal or DirectX 12: the same Rust and
the same WGSL. `bun run port <examples>` draws each example through WebGPU, a picture to compare
with `main`'s (`--browser=firefox` in Firefox); the pitfalls met are in `legacy/crates/renderers/wgpu/README.md`.

## Checking a change

- **Its drawing**: `bun run port` as above, and the visual tests (`bun run test:visual`, drawn on the CPU by
  SwiftShader, as in the checks).
- **Its speed**: `bun run perf` and `bun run profile <examples>` (frames, CPU and GPU time per part), before and after
  on the same machine ([performance](./performance)); the benchmark (`bun run bench`) against iTowns.
- **Its size**: the budgets of `scripts/build/size.ts`, which the build checks.
- **The rest**: the list of `CONTRIBUTING.md`, "Before merging into `main`".

## The examples' five versions

Each example is written five times: in TypeScript (`examples/<slug>/main.ts`), React (`examples/react/<slug>`),
Python (`examples/python/<slug>.py`), React Native (`examples/react-native/<slug>`) and as a web component
(`examples/element/<slug>`: its page with `<isard-map>`, its simple options as attributes, and the TypeScript script
awaiting the map from it), each as one would write it,
its values in the code (a reader of the docs sees them where they act). They are kept in step by the visual tests
(`bun run test:visual`): each example is drawn offline from recorded data, and its Python version (the script's state
replayed by the notebook widget, its WFS answered from the same recordings), its React Native version (on React
Native for Web) and its web component version are drawn too and compared with the TypeScript version's picture. A
change of an example made in one version only fails, naming the version that drifted (`<slug>.python`,
`<slug>.react-native`, `<slug>.element`). The animated ones (the wind's, drawn at a fixed time in TypeScript and its
web component only) are left out of the Python and React Native comparisons.

An example is listed once, in `docs/examples/catalog.ts` (its title, category, description, the version it came
with): the gallery of the site, its sidebar, `examples/index.html` and the tables of `examples/README.md` come from
there (`bun run docs:examples` writes the last two, the tests check they are written). Its thumbnail is
`docs/public/thumbs/<slug>.webp`, taken from its page over the network by `bun run docs:thumbs <slug>` (half its 640 ×
400 page, its panel and controls left out). The site's build writes each example's StackBlitz projects
(`scripts/docs/stackblitz.ts`): its TypeScript, React and web component versions with the files they reach, run by Vite with
isard from npm, so an example that calls what the last release has not got waits for the next one. The sandbox
(`/sandbox`) runs the TypeScript, React, web component and Python versions in the site itself, against the package as
it is built (`scripts/docs/sandbox.ts` copies it into the site with its declarations, React bundled as modules, and
isard-map's Python): an example runs there as soon as it is merged. Its editor, Monaco, and Python, Pyodide, are
loaded from jsDelivr at fixed versions; a Python script runs as in a notebook, the widget's own script drawing its map
and its clicks going back to its Python (`anywidget` played by `docs/.vitepress/theme/sandbox/python.ts`).

`bun run build` ends with the sizes of what the package ships, gzipped: the engine (`isard_webgpu_bg.wasm`), the
modules the workers load (point clouds, Potree, 3D Tiles, SOG, Draco, KTX2, tessellation, grids), the geodesy module,
the package's modules, the engines' bindings and the workers. Each has a
budget about 5 % above its size when it was set, in `scripts/build/size.ts`: over one, the build fails, and so do the
checks. A growth is then raised there deliberately, in the commit that makes the code bigger (`bun scripts/build/size.ts`
checks the last build again).

## Release

Raising the version is the release: set it in `packages/typescript/package.json` and in `[workspace.package]` of the root `Cargo.toml`,
describe it in `CHANGELOG.md`, check it, then push it to `main`. One command prepares the three packages at once:

```sh
bun run release:prepare 2.1.0    # the three at 2.1.0: isard (its package, the crates, the QGIS plugin),
                                 # isard-react-native and isard-map, their page's script and widget made for it, the
                                 # changelog's [Unreleased] made the version's section, then release:dry
```

Pushed as a pull request and merged, the Release workflow publishes the three: isard and isard-react-native on npm,
isard-map on PyPI.

```sh
bun run release:dry   # build, lint, types, tests, the package packed: its file list (nothing published)
```

Once the checks pass on that push, the Release workflow sees a version that is not on npm yet: it builds the package,
publishes it through npm's trusted publishing (no token on any machine; with provenance from a public repository, npm
refusing it from a private one), then tags the commit
`v<version>` with a GitHub release of its changelog section. The pushes that leave the version alone publish nothing.
`release:dry` stops if the changelog does not describe the version, a crate has another version, or no package has a
version npm does not have. Trusted publishing is set up once on npmjs.com, in each package's settings (publisher:
GitHub Actions, this repository, workflow `release.yml`, no environment, `npm publish` allowed).

`isard-react-native` takes isard's version (`packages/react-native/package.json`, since 2.0.0): one number says which
go together. Raised and pushed, the same workflow publishes it, after isard when both are new (its page loads isard, by default the version of
`packages/typescript/package.json` when its page's script was made: `bun run build` in the package, checked by the tests).
Its manifest is published without its scripts and its `workspace:` development dependencies. npm has no settings for a
package before its first version: that one is published from a machine logged in to npm, then the workflow is added
as its trusted publisher; until then the workflow leaves it out.

```sh
npm login
bun scripts/release/release.ts --first   # the first version of each package npm does not have, as the workflow publishes the next ones
```

`npx isard …` runs isard's command line (`apps/tools`, in Rust) from the binary of the machine, the way Biome ships
its own: the Release workflow builds it for five platforms (job `binaries`) and publishes each in its own package,
`isard-cli-darwin-arm64`, `isard-cli-darwin-x64`, `isard-cli-linux-x64`, `isard-cli-linux-arm64`, `isard-cli-win32-x64`
(`scripts/release/cli-packages.ts`), at isard's version and before it; isard is packed with them as optional
dependencies, npm installing the machine's only, and `packages/typescript/bin/isard.js` runs it. Their first versions
are the placeholders 0.0.0 `--first` publishes; until they are on npm, the workflow does not publish isard.

`isard-map`, the Python package, takes isard's version too (`packages/python/pyproject.toml`): raised and pushed,
the Release workflow builds it (`uv build`) and publishes it on PyPI through PyPI's trusted publishing (a pending
publisher before its first version: this repository, workflow `release.yml`). Its widget loads isard at the version
of `packages/typescript/package.json` when its script was made: a release of isard makes it again
(`bun packages/python/scripts/build-widget.ts`, checked by `bun run test:python`), and a version of `isard-map` takes
the new isard to PyPI.

```sh
bun run test:python   # the widget's script as its sources make it, ruff, pytest (the examples' Python run too)
```
