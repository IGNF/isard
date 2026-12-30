# The Rust crates

isard's Rust is one workspace (`Cargo.toml` at the root). Its libraries are in `crates/`, one folder per level, a crate's level being its folder ([how the parts
talk](../docs/architecture.md), [why they are cut this way](../docs/contribute/decisions.md)):

- [`domain/`](domain/): what to show and by which rules: [`analysis`](domain/analysis/), [`geodesy`](domain/geodesy/),
  [`layers`](domain/layers/), [`map`](domain/map/), [`services`](domain/services/) and
  [`widgets`](domain/widgets/);
- [`technique/`](technique/): how to draw or compute, without knowing what a map is:
  [`graphic-engine`](technique/graphic-engine/) (the formats, the geometry made ready for the GPU, the renderer's draw
  lists, materials and frame graph, the WGSL) and [`data`](technique/data/) (the data the engine draws, with their
  style);
- [`systems/`](systems/): what touches the outside (network, files, clock, threads, GPU, browser):
  [`system`](systems/system/) (the ports and their browser and native implementations) and
  [`rhi`](systems/rhi/) (the GPU's memory port and the description of pipelines, its backends `wgpu` and `metal` as
  features).

A level depends only on its own and on those below it, domain → technique → systems (`bun run lint`).

They are pure libraries: no `wasm-bindgen`, no `cdylib`, but two optional features, `isard-system`'s `web`, the one place
that calls the browser, and `isard-rhi`'s `wgpu`. Two hosts build on them: the page's engine,
[`bindings/engine`](../bindings/engine/README.md), which the npm package loads, and the native application,
[`apps/native`](../apps/native/README.md), which uses none of `bindings/`. The other WebAssembly modules of the SDK are
built by the crates of [`bindings/`](../bindings/README.md), one per module (`bindings/geodesy` for `isard-geodesy`), which
hold the JavaScript boundary and no computation.

## Where to start

Where the work goes, by what you want to change.

| I want to… | Where |
|---|---|
| change a projection, the geoid, the convergence | `crates/domain/geodesy/src/projection/`, `crates/domain/geodesy/src/geoid.rs`, checked against PROJ (`cargo run -p isard-tools -- proj-check`) |
| add a remote service (geocoding, routing, altitudes, a catalog) or another provider | `crates/domain/services/src/` (a trait per service, `geoplateforme.rs` its default implementation), checked on recorded answers (`tests/fixtures/services.json`); the SDK's function declared in `bindings/services/src/services.rs` |
| add a raster format | its bytes read in `crates/technique/graphic-engine/src/formats/` (as `tiff.rs`, `nitf.rs`), its grid and tiles in `crates/domain/layers/src/xyz/` (as `cog.rs`, `nitf.rs`), a tile of another grid planned by `xyz/reprojection.rs`; in `packages/typescript/src/cartography/` only what loads the module (`archives.ts`) and gives the engine the grid (`raster.ts`); its tests in `crates/domain/layers/tests/` ([Rasters](../docs/contribute/domain.md#rasters)) |
| change the vector tiles or their style | their reading: `crates/domain/layers/src/mvt.rs`, checked against `@mapbox/vector-tile` (`tests/fixtures/mvt.json`); their features' styles: `crates/domain/layers/src/maplibre_style/` and `vector_tiles/styles.rs`, checked against MapLibre (`tests/fixtures/maplibre-style.json`), the values per primitive in `crates/technique/data/src/style.rs`; the rest: `packages/typescript/src/cartography/vectortiles/`, `crates/domain/layers/src/vector_tiles/drawn.rs` |
| change the labels | `crates/domain/layers/src/labels/api.rs` (the public API), `packages/typescript/src/cartography/symbols.ts`, `crates/domain/layers/src/labels/placement.rs` and `placement/` |
| read a new 3D Tiles format or extension | `crates/domain/layers/src/city/tiles3d/content/` (the content), `crates/domain/layers/src/city/tiles3d/tileset.rs` and `source.rs` (the tileset and its tree) |
| change point clouds | `crates/domain/layers/src/lidar/`, `packages/typescript/src/lidar/` |
| change the camera, a flat view, the tiles in view | `crates/domain/map/src/camera.rs`, `camera/tiles.rs` |
| draw a new layer over the ground | its state and draw lists in `crates/domain/layers/src/<trade>/`, its material in `crates/technique/graphic-engine/src/renderer/material.rs` and its vertices and steps in `material/`, its WGSL in `crates/technique/graphic-engine/src/shaders/`, its page API in `bindings/engine/src/`, the module of its trade |
| add a public option, setter or getter | declared in Rust and generated (`bun run api`; the skill `generated-api`) |
| move work off the main thread | a worker's job (`packages/typescript/src/workers/`, the skill `add-a-worker-message`) or a module of `bindings/` |

## Rules the crates follow

Those of [where the domain code lives](../docs/contribute/domain.md) and of [CONTRIBUTING.md](../CONTRIBUTING.md) (Cargo's
layout, the tests inline, every `unsafe` justified), and:

- Visibility says who reads an item: `pub(super)` its parent module only (the parts of a folder), `pub(crate)` the
  rest of the crate, `pub` what leaves it. A module is `foo.rs` next to its `foo/` folder, never a `mod.rs`.
- An error the caller only reports is a `String`; where the caller acts on it (a retry, an absence), it is an enum of the
  module (`FetchError`). At the boundary with JavaScript, a `JsValue` at the boundary with JavaScript (`#[wasm_bindgen]`
  methods); a layer that cannot load says so in the console (`isard_system::platform::warn`) rather than failing the
  frame.
- Anything read from the network is checked before it is used or allocated: a malformed tile or file is an error,
  never a panic (the decoders are fuzzed, see [`fuzz/`](../fuzz/README.md)).
- f64 on the CPU, f32 relative to the camera on the GPU: centimetres at any zoom.
- In `bindings/engine`, a render module's JavaScript bindings (its `#[wasm_bindgen] impl Engine` block) go in its own
  `bindings.rs` once the module is a folder; the shaders are the graphic engine's
  (`technique/graphic-engine/src/shaders/`), the uniforms a `#[repr(C)]` struct written whole.
