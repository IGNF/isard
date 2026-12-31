# Develop and release

## Layout

The [architecture](../architecture) shows how the parts work together. The repository holds a Rust workspace (`Cargo.toml`: the crates) and a Bun workspace (`package.json`: the package,
the demo, the benchmark, the examples, these docs), side by side at the root, with their tools: `rustfmt.toml` for
Rust, `biome.json` (format and lint) and `tsconfig.base.json` for TypeScript.

```
crates/domain/                  what to show, without a GPU nor a browser: geodesy (ellipsoids, geoid, projections), map (camera,
                                navigation, time, layers' order), layers (the data displayed, a module per kind), analysis,
                                services, widgets
crates/technique/               how to draw, without knowing what a map is: graphic-engine (formats, geometry, the renderer, the
                                WGSL), data (the features in columns, their style)
crates/systems/                 what touches the outside: rhi (the GPU, through wgpu or Metal), system (network, clock, tasks, images)
bindings/engine/                the page's engine: the map and its layers exported to JavaScript, a module a trade
bindings/                       the other WebAssembly modules, loaded apart from the engine, one crate each
apps/tools/                     the native command line `isard`: data prepared before the map (GeoJSON and GeoTIFF reprojected,
                                heights, panorama attitudes), the projections checked against PROJ; each crate played on its own
                                (a file inspected, the tiles a camera chooses, a layer's draw list)
packages/typescript/            the npm package isard: GeoMap, layer handles, overlays, workers, isard/react
packages/ui/                    isard/ui, in the same npm package: markers, popups, panels, controls, their React components
packages/python/                the Python package isard-map (PyPI): the map as a Jupyter widget, a page driven by messages
                                in it (js/widget.ts, bundled into src/isard_map/static/widget.js)
apps/demo/                      the demo; apps/bench/: isard, iTowns and 3DTilesRendererJS on the same scenario; apps/viewer/: the
                                viewer of local files and its bridge (bun scripts/dev/viewer.ts serves it); apps/mobile/: the Expo app
                                of the examples on a phone; apps/native/: isard-native, the map in a native window through wgpu
                                or on Metal ([The native app](./native))
examples/                       one page per example, as an application would write it; examples/react/: the same in React;
                                examples/python/: the examples the notebook widget can draw, in Python; examples/element/:
                                the same as a web component
docs/                           this site (VitePress)
scripts/                        build (and its size budget), dev server, release
```

### The package's sources

Cut by trade, with a base every trade uses ([the rules and the table of the trades](../contribute/domain)):

```
packages/typescript/src/
  index.ts, formats.ts, projections.ts, geoplateforme.ts, military.ts, element.ts, three.ts   the entry points: the
                                                           names of generated/ and those written by hand
  generated/                                               everything generated, and only that, not in git: the classes,
                                                           options and types declared in Rust, in the trades' folders
                                                           again (`bun run api`); wasm/, the modules' bindings
  map.ts, settings.ts, types.ts                            GeoMap, its options and public types
  engine-loader.ts                                         the engines and workers loaded (assetsUrl), at the root:
                                                           their URLs are next to it in dist and in bundles
  geodesy/      the CRSs, UTM and MGRS (generated/geodesy/geodesy.ts, from bindings/geodesy: the class Crs, getCrs,
                registerCrs, gridNorth, over the geodesy module, module.ts), a WKT's CRS (wkt.ts, crsOfWkt)
  data/         the features and their layers (features.ts: fills, lines, circles, under generated/data/features.ts,
                from isard_layers::feature_layers::api), their columns and GeoArrow, a file given by its URL
                (files.ts); the formats themselves are read in Rust (bindings/features)
  networks/     the network layer
  relief/       the geoid's height, the ground shaders; the relief's tiles are the engine's
  weather/      the wind read from images; the grid module's tasks (worker/)
  lidar/        the point clouds' tasks (worker/); the layer itself is generated
  city/         extrusions, 3D Tiles, the models' numbers, trees, volumes; the tasks of 3D Tiles, models, IFC and placed
                things (worker/)
  services/     the services module loaded; its functions are generated
  cartography/  basemaps, raster layers and their sources (COG, NITF, PMTiles, MBTiles, GeoPackage, OGC API), vector tiles
                (vectortiles.ts and vectortiles/, vectors.ts), labels (symbols, glyphs, icons), the Géoplateforme, the CRS
                and MGRS grids drawn
  imagery/      panoramas, photos, Panoramax, videos and their KLV, images projected
  defense/      military symbols (isard/military)
  analysis/     lines of sight, the clipping volume's handles
  map/          GeoMap's parts: the layers' order, overlays and controls, frame loop, hover picking, engines,
                the canvas, credits, the description of a map, effects, immersive sessions. The page's `MapModel`
                (bindings/map) keeps the layers' order, the clock and the sun across its engines; `clock.ts` is only
                the frame glue over it; `description-state.ts` brings the map to another description (`setSpec`);
                `gestures.ts` reads the mouse, touch and keys; `style-sheet.ts`, the CSS of what the map puts in the page
  layers/       the layers' base (layers.ts), custom and shader layers
  style/        a MapLibre style's types (style.ts) and the values of a style for the features the page lists (values.ts:
                its expressions evaluated in Rust, isard-layers::feature_layers::values)
  decoding/     the workers: the tasks' protocol (tasks.ts), the page's pool (task-pool.ts), what a worker does with a task
                (task-runner.ts), the modules' loading (task-modules.ts)
  ui/           the entries of isard/ui: the widgets themselves are packages/ui
  util/         Web Mercator on the page (geo.ts), colors, requests (the page's headers: requests.ts; those that
                fail: fetch.ts), GeoJSON's types, guards of outside data, an LRU
  bind/         what the framework bindings share, free of any framework: a layer's changes, their order
  react/        isard/react: the components and hooks
  workers/      the worker's entry point and the page's without workers (each bundled on its own); the tasks in each
                trade's worker/ folder
  wasm/         the engines' bindings (generated by the build)
packages/typescript/test/ the same folders, a test per module mostly; shared/: the fakes of the engine and the DOM,
                the map's harness
packages/typescript/vite.js the Vite plugin (isard/vite)
```

The files of `packages/typescript/src/generated/` are made at each build, by `bun run api` from the Rust declarations
and by wasm-bindgen (`wasm/`), and are not in git ([the skill `generated-api`](https://github.com/IGNF/isard/blob/main/.agents/skills/generated-api/SKILL.md)).

The crates of `crates/domain` and `crates/technique` have no GPU and no I/O of their own: they are tested natively. The
package is tested by `bun test`.

## Commands

Requires Rust (the version of `rust-toolchain.toml`, which rustup installs with its components and the
`wasm32-unknown-unknown` target), `wasm-bindgen-cli` at the version of the `wasm-bindgen` crate in `Cargo.lock` (the
build stops with the command to install it otherwise), and Bun.

```sh
bun install
bun run dev          # builds quickly, serves the demo on :5180 and the examples on /examples/, then builds again what
                     # each change reaches (reload the page); --bench adds the benchmark on /bench/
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
cargo run -q -p isard-tools -- inspect examples/wind/gfs-wind-10m.grib2       # isard-layers' fields: each grid
cargo run -q -p isard-tools -- inspect crates/domain/layers/data/tiles3d/lille_L11_00.b3dm  # isard-layers: the tile decoded
cargo run -q -p isard-tools -- inspect crates/domain/layers/data/lidar/paris_header.bin \
  --page crates/domain/layers/data/lidar/paris_page.bin --chunk crates/domain/layers/data/lidar/paris_4-4-10-1.laz  # isard-layers: COPC
cargo run -q -p isard-tools -- tiles --zoom 15 --pitch 60     # isard-map: the tiles the camera chooses
cargo run -q -p isard-tools -- draws                          # isard-layers: the draw lists, the frame's passes
```

## A layer from end to end

A layer crosses four parts, the same way each time; `addCircles` as an example:

1. **The API**: its method, its options and its style are declared in Rust
   (`crates/domain/layers/src/feature_layers/api.rs`), from which `bun run api` generates `map.addCircles` and the class
   `CircleLayer` (`generated/data/features.ts`), the handle the page keeps. Its hand-written base,
   `FeatureLayerBase` (`packages/typescript/src/data/features.ts`), makes the data's geometry into arrays and hands the engine
   the style as it was written, in JSON.
2. **The bindings**: the engine's methods are Rust functions exported by `#[wasm_bindgen]`, under their JavaScript name
   (`addCircles` in `bindings/engine/src/data/features/circles.rs`; `styleFeatures`, which reads a style and works out each
   feature's values, in `bindings/engine/src/data/features/bindings.rs`); the build makes their TypeScript types
   (`packages/typescript/src/generated/wasm/isard_webgpu.d.ts`).
3. **The engine**: the layer itself, its state and its draw list, without a GPU (`CircleLayer` in
   `crates/domain/layers/src/feature_layers/circles.rs`), drawn each frame among the others by the renderer, on wgpu or
   Metal. Its WGSL is the graphic engine's, one source for every backend
   (`crates/technique/graphic-engine/src/shaders/layers/features/circles.wgsl`).
4. **The example and the docs**: the example in its four versions, its page in `docs/` and its entry in
   `docs/examples/catalog.ts` (below), the method in `docs/api.md`.

### Adding an option to a layer

1. Add the field to the layer's options in its trade's `api.rs`, with its doc comment and its `#[api(…)]` attribute: copy a
   neighbour's (`drape` in `crates/domain/layers/src/city/tiles3d/api.rs`), the attributes are explained at the top of
   `feature_layers/api.rs`.
2. Use it in the layer, in the same trade.
3. Run `bun run api`: the TypeScript method, React, the web component, Python and the reference are generated from it. Never
   edit a file of `packages/typescript/src/generated/`.
4. Add a test and a line to `CHANGELOG.md`.

In the page the map is drawn through WebGPU, in the native application through Vulkan, Metal or DirectX 12: the same
Rust and the same WGSL. `bun run port <examples>` draws each example through WebGPU, a picture to compare
with `main`'s (`--browser=firefox` in Firefox); the pitfalls met are in `bindings/engine/README.md`.

## Checking a change

- **Its drawing**: `bun run port` as above, and the visual tests (`bun run test:visual`, drawn on the CPU by
  SwiftShader, as in the checks).
- **Its speed**: `bun run perf` and `bun run profile <examples>` (frames, CPU and GPU time per part), before and after
  on the same machine ([performance](./performance)); the benchmark (`bun run bench`) against iTowns.
- **Its size**: the budgets of `scripts/build/size.ts`, which the build checks.
- **The rest**: the list of `CONTRIBUTING.md`, "Before merging into `main`".

## The examples' four versions

Each example is written up to four times: in TypeScript (`examples/<slug>/main.ts`), React (`examples/react/<slug>`),
Python (`examples/python/<slug>.py`) and as a web component
(`examples/element/<slug>`: its page with `<isard-map>`, its simple options as attributes, and the TypeScript script
awaiting the map from it), each as one would write it,
its values in the code (a reader of the docs sees them where they act). What one of them cannot do is left out: no
Python where the page's own code is the subject (three.js, an immersive session), for instance. All but the React version
are kept in step by the visual tests (`bun run test:visual`): each example is drawn offline from recorded data, and its Python version (the script's state
replayed by the notebook widget, its WFS answered from the same recordings) and its web component version are drawn
too and compared with the TypeScript version's picture. A change of an example made in one version only fails, naming
the version that drifted (`<slug>.python`, `<slug>.element`). The animated ones (the wind's, drawn at a fixed time in
TypeScript and its web component only) are left out of the Python comparison. The React version is compiled, not drawn:
open it after a change of its example (`/examples/react/<slug>/` of `bun run dev`).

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
modules loaded apart (point clouds, 3D Tiles, Draco, KTX2, vector tiles, archives, services…), those embedded in the package
(geodesy, features, map…), the package's modules, the engines' bindings and the workers. Each has a
budget 5 % above its size when it was set, in `scripts/build/modules.ts` or `scripts/build/size.ts`: over one, the build fails, and so do the
checks. A growth is then raised there deliberately, in the commit that makes the code bigger (`bun scripts/build/size.ts`
checks the last build again).

## Release

Raising the version is the release: set it in `packages/typescript/package.json` and in `[workspace.package]` of the root `Cargo.toml`,
describe it in `CHANGELOG.md`, check it, then push it to `main`. One command prepares the two packages at once:

```sh
bun run release:prepare 2.1.0    # both at 2.1.0: isard (its package, the crates, the QGIS plugin) and isard-map,
                                 # its widget made for it, the changelog's [Unreleased] made the version's section,
                                 # then release:dry
```

Pushed as a pull request and merged, the Release workflow publishes both: isard on npm, isard-map on PyPI.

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

npm has no settings for a package before its first version: that one is published from a machine logged in to npm,
then the workflow is added as its trusted publisher; until then the workflow leaves it out.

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
