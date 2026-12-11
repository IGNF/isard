# The former base's crates

These are the crates isard ships today, moved here from `crates/` on 2026-11-26 while the target architecture is built
in [`crates/`](../../crates/README.md). They are frozen: fixes only, no new notion; a notion moves to `crates/` when it
is ported, and nothing in `crates/` depends on them (`scripts/lint/dependency-rule.ts`). What follows describes them as
they are. `geodesy` already belongs to the target and stays in `crates/`.

isard's core is a Rust workspace (`Cargo.toml` at the root) compiled to WebAssembly. The TypeScript package
(`packages/typescript`) loads the modules it builds and drives them; the [architecture](../../docs/architecture.md) shows how
the two sides work together. The same domain computations also run natively, before the map, in a command line
(`tools`).

**Crates follow the layers, folders follow the trades.** Cargo enforces dependencies only between crates, so the
boundaries that must hold for years are crate boundaries: the pure computation (`core`), the scene without a GPU (`scene`: the layers' state and draw lists),
the map without a GPU (`engine`: its camera's moves, its layers and their loading within budgets, its host behind ports),
the renderers gathered in `renderers/` (`renderers/wgpu`, `renderers/metal`: the only crates that know the GPU, each
drawing the scene's lists), the command line (`tools`). Within a crate, each trade has a folder named as it
is in the engine and in the SDK (`core/src/cartography/`, `core/src/city/`…). A trade gets a crate of its own only
when it is loaded apart, for performance (`lidar`, `weather`, `tiles3d`: a WebAssembly module fetched only by the maps
that use it), or owned by another team and kept self-contained (`geodesy`). The trades, the base and the rules:
[where the domain code lives](../../docs/contribute/domain.md).

```mermaid
flowchart TB
  subgraph base["The map: every page loads it"]
    engine["<b>renderers/wgpu</b><br/>the renderer: WebGPU"]
    map["<b>engine</b><br/>the map without a GPU:<br/>camera moves, layers, budgets, host ports"]
    scene["<b>scene</b><br/>the layers' state and draw lists,<br/>the frame's graph"]
    core["<b>core</b><br/>the base: camera, views, tiles in view,<br/>raster pool, draw list, geometry, styles<br/>the trades: cartography, relief, city,<br/>networks, analysis, imagery"]
  end
  geodesy["<b>geodesy</b><br/>ellipsoids, geoid, projections,<br/>convergence, ECEF and ENU"]
  tools["<b>tools</b><br/>the command line: data<br/>prepared before the map<br/><i>native</i>"]
  subgraph addons["Loaded apart: a module each, decoded in workers, with its first layer"]
    tiles3d["<b>tiles3d</b><br/>3D Tiles: tree, traversal, decoding"]
    lidar["<b>lidar</b><br/>COPC, EPT, Potree: octree, traversal, LAZ"]
    weather["<b>weather</b><br/>GRIB2 and NetCDF → grids,<br/>the flow layers' particles"]
  end
  metal["<b>renderers/metal</b><br/>Metal without wgpu<br/><i>native</i>"]
  engine --> map
  metal --> scene
  map --> scene
  scene --> core
  engine --> core
  engine --> weather
  engine --> tiles3d
  engine --> lidar
  tiles3d --> core
  tiles3d --> lidar
  lidar --> core
  weather --> core
  core --> geodesy
  tools --> geodesy
```

| Crate                                   | Package             | In one line                                                                                                                                                                                                                                                                           | Browser            |
| --------------------------------------- | ------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------ |
| [`geodesy`](../../crates/domain/geodesy/)                   | `isard-geodesy`     | the domain computations: the bodies' ellipsoids, ECEF and east-north-up frames, the French geoid, the built-in projections forward and inverse with their convergence and scale factor, attitudes turned to true north; the SDK's built-in CRSs through its module (`bindings/geodesy`) | no                 |
| [`core`](core/)                         | `isard-core`        | where things are, and what the GPU gets from them: the base (camera and its flat views, tiles in view, draw list, geometry, styles) and the trades' computations, a folder each                                                                                                       | no                 |
| [`tiles3d`](tiles3d/)                   | `isard-tiles3d`     | the 3D Tiles tree, its traversal, the decoding of b3dm, pnts, glb (meshopt, Gaussian splats)                                                                                                                                                                                          | no                 |
| [`lidar`](lidar/)                       | `isard-lidar`       | point clouds (COPC, EPT, Potree): header, octree hierarchy, traversal, LAZ chunks                                                                                                                                                                                                     | no                 |
| [`weather`](weather/)                   | `isard-weather`     | GRIB2 and NetCDF files read into grids (a model's wind), the wind through a city's streets, the flow layers' particles                                                                                                                                                                | no                 |
| [`renderers/wgpu`](renderers/wgpu/)     | `isard-wgpu`        | the engine exported to JavaScript, on wgpu (WebGPU): the ground, the layers, the passes, picking                                                                                                                                                                                      | yes                |
| [`engine`](engine/)                     | `isard-engine`      | the map without a GPU, which every renderer drives: its camera and how it moves, its layers and their loading within the GPU's and the cache's budgets, the frame prepared in its order, its host behind ports (clock, tasks, network, images; a browser's or a native app's)                 | through wgpu       |
| [`scene`](scene/)                       | `isard-scene`       | the scene without a GPU (#529): the layers' state and what they prepare each frame, their draw lists, the frame walked from its graph                                                                                                                                                 | no                 |
| [`renderers/metal`](renderers/metal/)   | `isard-metal`       | the second renderer, Metal without wgpu (#529): the frame's graph walked on `isard-rhi`'s Metal backend, the scene's lists drawn from the same WGSL and material descriptions, compared with wgpu's pictures | no (native, Apple) |
| [`renderers/scenes`](renderers/scenes/) | `isard-test-scenes` | the scenes the renderers' tests draw alike (their data, how two pictures are compared): a dev-dependency of the renderers                                                                                                                                                             | no (tests)         |
| [`tools`](tools/)                       | `isard-tools`       | the command line `isard`: GeoJSON and GeoTIFF reprojected, altitudes to ellipsoidal heights and back, panorama attitudes to true north, the projections checked against PROJ                                                                                                          | no (native)        |

`geodesy` depends on nothing of the others; the others on it for the domain; `weather`, `tiles3d` and `lidar` on
`core`; `scene` on them; `engine` on `scene`; the renderers on `scene` (and `renderers/wgpu` on `engine`). Nothing
depends on a renderer or on `tools` but the native application (`apps/native`, outside `legacy/crates/`: an application, not
a layer), which opens the map in a window. Three classes, checked by `bun run lint` (`scripts/lint/dependency-rule.ts`):

- **pure**: `geodesy`, `core`, `scene`, `tiles3d`, `lidar`, `weather`: no GPU, no browser, no I/O (but behind the
  features building their WebAssembly module), tested natively;
- **without a GPU**: `engine`, whose host may be a browser (`host::web`, web-sys and js-sys on wasm32) or a native
  app (`host::native`);
- **the renderers**: `renderers/wgpu`, and `renderers/metal`, which never depends on wgpu, so that what it draws proves
  the scene needs nothing of it. Their GPU memory, pipelines and devices are the target's `isard-rhi` backends
  (`crates/systems/rhi`), their materials, draw lists and WGSL `isard-graphic-engine`'s; what stays here walks a
  frame's graph on each API.

`tools` is the pure crates' I/O for a machine, files in and out.

## The base and the crates loaded apart

The map itself is `core` (where things are and what the GPU gets from them), `scene` and `engine` (the layers and the
map, without a GPU), and `renderers/wgpu`, which draws them. Every page loads them, as `isard_webgpu_bg.wasm`.

The three others each read a family of formats, and are loaded apart: their decoding runs in the workers, from a
module of its own (the next section), loaded with the first layer that needs it. A map without 3D Tiles, point
clouds or grids never downloads them.

What the engine keeps of them, and what they would need to stand on their own:

| Crate     | In the engine                                                                                                                                                                                                                                | On its own                                                                                                                                                                                                   |
| --------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `weather` | the flow layers' particles (`flow`); the workers read the grids, and the page hands them to the engine as any field                                                                                                                          | its readers depend on no other crate; a pure Rust GRIB2 (CCSDS packing included) and classic NetCDF reader, but for `street` (the wind through a city's streets, isard's own); `flow` on `core` (the camera) |
| `tiles3d` | the tree and its traversal (on the main thread), the glTF decoder of the models layer (`addModel`) and of the tiles decoded without workers; the engine meets 3D Tiles in its 3D Tiles layer, the models layer and the draping over 3D tiles | depends on `core` (the camera, the tiles' loading state) and `lidar` (pnts)                                                                                                                                  |
| `lidar`   | the octree traversal (on the main thread)                                                                                                                                                                                                    | depends on `core` (the camera, the tiles' loading state)                                                                                                                                                     |

The loading state of the tiles of a tree and the GPU memory budget the layers share are in `core`'s base (`loading`),
not in a crate loaded apart: the engine's frame and its vector layers use them too. `tiles3d` and `lidar` linked
into the engine, with its 3D Tiles and point cloud layers and their shaders, weigh about a fifth of the WebGPU module
(measured on 2026-11-18, some 530 KB of 2.65 MB of code and data before `wasm-opt`): a build of the engine without
them is possible behind cargo features, but none is shipped, since the npm package carries one engine.

All crates are `publish = false`: none is a library with a stable API yet. `weather`'s readers are the nearest to one.

## The modules

`bun run build` (`scripts/build/build.ts`) compiles the crates to ten WebAssembly modules. Each module is loaded only when
it is needed, by the page or by its workers:

```mermaid
flowchart LR
  subgraph page["The page (main thread)"]
    webgpu["isard_webgpu_bg.wasm<br/><i>renderers/wgpu</i>"]
  end
  subgraph decoding["Decoding workers"]
    t3d["isard_tiles3d_bg.wasm<br/><i>tiles3d + module</i>"]
    sog["isard_sog_bg.wasm<br/><i>tiles3d + module + sog</i>"]
    draco["isard_draco_bg.wasm<br/><i>bindings/draco</i>"]
    ktx2["isard_ktx2_bg.wasm<br/><i>bindings/ktx2</i>"]
    collada["isard_collada_bg.wasm<br/><i>bindings/collada</i>"]
    pts["isard_points_bg.wasm<br/><i>lidar + module</i>"]
  end
  subgraph basemap["Basemap workers"]
    tessm["isard_vector_tiles_bg.wasm<br/><i>core + module</i>"]
    gridm["isard_grid_bg.wasm<br/><i>weather + module</i>"]
  end
  geo["isard_geodesy_bg.wasm<br/><i>geodesy + module, in the package</i>"]
```

| Module                  | Built from                         | Loaded                                                                                                           |
| ----------------------- | ---------------------------------- | ---------------------------------------------------------------------------------------------------------------- |
| `isard_webgpu_bg.wasm`  | `renderers/wgpu`                   | by every map                                                                                                     |
| `isard_points_bg.wasm`  | `lidar` with `module`              | by the decoding workers, with the first point cloud                                                              |
| `isard_potree_bg.wasm`  | `lidar` with `module` and `brotli` | by the decoding workers, with the first BROTLI Potree node                                                       |
| `isard_tiles3d_bg.wasm` | `tiles3d` with `module`            | by the decoding workers, with the first tile of a 3D Tiles layer or a model                                      |
| `isard_sog_bg.wasm`     | `tiles3d` with `module` and `sog`  | by the decoding workers, with the first SOG file of splats (`addSplats`): the 3D Tiles module and a WebP decoder |
| `isard_draco_bg.wasm`   | `bindings/draco` (target)          | by the decoding workers, with the first tile of Draco geometry                                                   |
| `isard_ktx2_bg.wasm`    | `bindings/ktx2` (target)           | by the decoding workers, with the first KTX2 image                                                               |
| `isard_collada_bg.wasm` | `bindings/collada` (target)        | by the decoding workers, with the first COLLADA model (`addModels({ format: 'collada' })`)                       |
| `isard_geodesy_bg.wasm` | `geodesy` with `module`            | embedded in the package, compiled the first time a CRS needs it                                                  |
| `isard_vector_tiles_bg.wasm`    | `core` + `module`                  | by the basemap workers, with the first vector tile drawn as geometry                                             |
| `isard_grid_bg.wasm`    | `weather` with `module`            | by the basemap workers, with the first file `map.readGrids` reads or the first `streetWind`                      |

Each module's gzipped size has a budget in `scripts/build/size.ts`, and the build fails when a module goes over its budget.
The modules keep their names when their crate is renamed (`isard_points`, `isard_grid`): they name what the page
loads, not where it is built from.

## Where to start

| I want to…                                        | Look in                                                                                                                                                                                                                                                                            |
| ------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| draw a new layer over the ground                  | its state and draw lists in `scene/src/<trade>/` (as `scene/src/city/volumes.rs`; the target's in `crates/domain/layers`, as `feature_layers/circles.rs`), its material described in `graphic-engine/src/renderer/material.rs` and its WGSL in `graphic-engine/src/shaders/`, both renderers drawing it from them; its page API in `renderers/wgpu/src/render/layers/` (the `#[wasm_bindgen]` methods); its pure geometry in `core` (as `isard_graphic_engine::scene::shapes` for fills, `isard_graphic_engine::scene::pieces` for lines) |
| change a projection, the geoid, the convergence   | `../../crates/domain/geodesy/src/projection/`, `../../crates/domain/geodesy/src/geoid.rs`; checked against PROJ by `tests/fixtures/crs.json` (`cargo run -p isard-tools -- proj-check`)                                                                                                                                    |
| change the camera, a flat view, the tiles in view | `../../crates/domain/map/src/camera.rs`, `camera/plane.rs`, `camera/tiles.rs`, `core/src/view/tiles.rs`                                                                                                                                                                                               |
| work on one trade                                 | its folder in `core/src/<trade>/`, its layer in `renderers/wgpu/src/render/layers/`, its folder in the SDK: [the trades](../../docs/contribute/domain.md)                                                                                                                             |
| read a new 3D Tiles format or extension           | `crates/domain/layers/src/city/tiles3d/` (the content, the tileset and its tree)                                                                                                                                                                                                             |
| move work off the main thread                     | write it in `core` (or `lidar`), call it from the engine and from a module behind a `module` feature, as `core` does for the vector tiles                                                                                                                                          |
| read a new file format from the network           | its crate, bounds-checked, and a [fuzz target](../../fuzz/README.md)                                                                                                                                                                                                                  |

## Rules the crates follow

- What needs neither the GPU nor the browser goes into `geodesy`, `core`, `tiles3d`, `lidar` or `weather`, without
  I/O: tested natively, fast to iterate on (`scripts/lint/dependency-rule.ts`). A domain computation (geodesy,
  projections, orientation) goes into `geodesy`, where the map and the command line share it. In `core`, what every
  trade uses goes into the base, what one trade uses into its folder; a trade folder uses only the trades it declares,
  never in a cycle (`scripts/lint/trades.ts`).
- Every crate in Cargo's layout (`scripts/lint/crate-layout.ts`): `src/` the code, each module's unit tests inline at the end
  of its file (`scripts/lint/inline-tests.ts`), so that a trade's folder holds its tests; `tests/` the tests through the
  public API, those reading the repository's shared fixtures among them; `benches/`; `data/` the crate's own data and
  fixtures. No data file in `src/`.
- In `renderers/wgpu`, a render module's JavaScript bindings (its `#[wasm_bindgen] impl Engine` block) go in its own
  `bindings.rs` once the module is a folder (`render/layers/vectors/`, `render/layers/tiles3d/`…); the shaders are the
  engine's, one source for every renderer (`crates/technique/graphic-engine/src/shaders/`, the shared WGSL such as
  `view.wgsl` prepended by `isard_graphic_engine::shaders`), the uniforms a `#[repr(C)]` struct written whole. `Engine`'s own methods are grouped by concern in `engine/` (`camera`, `settings`, `frame`, `pick`, `scene`…),
  `engine.rs` keeping the struct, its constructor and its layers. A module is `foo.rs` next to its `foo/` folder, never a `mod.rs`.
- Visibility says who reads an item: `pub(super)` its parent module only (the parts of a folder), `pub(crate)` the
  rest of the crate, `pub` what leaves it (the API exported to JavaScript, the library crates' items).
- Errors are `Result<_, String>` inside the crates, a `JsValue` at the boundary with JavaScript (`#[wasm_bindgen]`
  methods); a layer that cannot load says so in the console (`js::warn`, `js::error`) rather than failing the frame.
- Anything read from the network is checked before it is used or allocated: a malformed tile or file is an error,
  never a panic (the decoders are fuzzed, see [`fuzz/`](../../fuzz/README.md)).
- f64 on the CPU, f32 relative to the camera on the GPU: centimetres at any zoom.
- Every `unsafe` block says why it is sound in a `// SAFETY:` comment.

## Commands

```sh
cargo test                                   # every crate, natively
cargo test -p isard-core                      # one crate
cargo run --release -p isard-tools -- help      # the command line
cargo bench -p isard-core                     # benchmarks: core, tiles3d
cargo clippy --all-targets -- -D warnings    # as the CI runs it (bun run lint runs the wasm targets too)
cargo clippy -p isard-wgpu --target wasm32-unknown-unknown -- -D warnings   # the engine
bun run build                                # the modules, their bindings, the package
```

The toolchain is pinned by `rust-toolchain.toml` (rustup installs it with the `wasm32-unknown-unknown` target);
`wasm-bindgen-cli` must be the version of the `wasm-bindgen` crate in `Cargo.lock`. See
[Develop and release](../../docs/guide/develop.md).
