# The Rust crates

isard's Rust is one workspace (`Cargo.toml` at the root) in two places, while the code moves to its target
architecture in the same repository:

- **`crates/`**: the target architecture, described in [the target architecture](../docs/contribute/target.md): its
  crates, their modules, the shared notions and the rules that go with them, each marked decided or proposed. One
  folder per level, a crate's level being its folder:
  - [`domain/`](domain/): what to show and by which rules; today [`geodesy`](domain/geodesy/) (ellipsoids, geoid,
    projections, ECEF and east-north-up frames), [`layers`](domain/layers/) (the vector tiles' MVT read into
    columns, their MapLibre style), [`services`](domain/services/) (geocoding, routes, altitudes, catalogs, the
    Géoplateforme's by default) and [`widgets`](domain/widgets/) (the widgets' logic: the scale bar);
  - [`technique/`](technique/): how to draw or compute, without knowing what a map is; today
    [`graphic-engine`](technique/graphic-engine/) (the protobuf reader, the geometry made ready for the GPU, the
    renderer's draw lists, materials and frame graph, the WGSL of every module, a vector tile's styles packed into
    texels) and
    [`data`](technique/data/) (the style of each feature, per primitive);
  - [`systems/`](systems/): what touches the outside (network, files, clock, threads, GPU, browser); today
    [`system`](systems/system/) (the `Fetch` and `Clock` ports, the browser's and the native implementations) and
    [`rhi`](systems/rhi/) (the GPU's memory port and the description of pipelines, its backends `wgpu` and `metal` as
    features).

  A level depends only on its own and on those below it, domain → technique → systems (`bun run lint`). Each notion
  arrives in its level's folder as it is ported.
- **[`legacy/crates/`](../legacy/crates/README.md)**: what is left of the former base (`renderers/wgpu`),
  which the npm package and the native app still build on. Frozen: fixes only.

A crate of `crates/` never depends on one of `legacy/` (`bun run lint`, `scripts/lint/dependency-rule.ts`): the
target is rebuilt notion by notion, not on the code it replaces, so that `legacy/` can go once everything is ported.
The reverse is allowed, and `apps/` and `packages/` use both.

The target's crates are pure libraries: no `wasm-bindgen`, no `cdylib`, but `isard-system`'s `web` feature, the one
place that calls the browser. Their WebAssembly modules for the SDK are
built by the entry points of [`bindings/`](../bindings/README.md), one crate per module (`bindings/geodesy` for
`isard-geodesy`), which hold the JavaScript boundary and no computation.

## Where to start

Today, most code is in `legacy/crates/` and in the TypeScript package; the target column says where the same work
goes once its crate exists (decided on 30 November 2026: [the target architecture](../docs/contribute/target.md)). Until
then, a fix goes to today's place, and a new feature follows [the transition rule](../docs/contribute/target.md#the-transition-rule).

| I want to… | Today (legacy, TypeScript) | Target |
|---|---|---|
| change a projection, the geoid, the convergence | `crates/domain/geodesy/src/projection/`, `crates/domain/geodesy/src/geoid.rs`, checked against PROJ (`cargo run -p isard-tools -- proj-check`) | the same: `isard-geodesy` is already the target |
| add a remote service (geocoding, routing, altitudes, a catalog) or another provider | `crates/domain/services/src/` (a trait per service, `geoplateforme.rs` its default implementation), checked on recorded answers (`tests/fixtures/services.json`); the SDK's function declared in `bindings/services/src/services.rs` | the same: `isard-services` is the target |
| add a raster format | its bytes read in `crates/technique/graphic-engine/src/formats/` (as `tiff.rs`, `nitf.rs`), its grid and tiles in `crates/domain/layers/src/xyz/` (as `cog.rs`, `nitf.rs`), a tile of another grid planned by `xyz/reprojection.rs`; in `packages/typescript/src/cartography/` only what loads the module (`archives.ts`) and gives the engine the grid (`raster.ts`); its tests in `crates/domain/layers/tests/` ([Rasters](../docs/contribute/domain.md#rasters)) | `isard-layers::xyz` |
| change the vector tiles or their style | their reading: `crates/domain/layers/src/mvt.rs`, checked against `@mapbox/vector-tile` (`tests/fixtures/mvt.json`); their features' styles: `crates/domain/layers/src/maplibre_style/` and `vector_tiles/styles.rs`, checked against MapLibre (`tests/fixtures/maplibre-style.json`), the values per primitive in `crates/technique/data/src/style.rs`; the rest: `packages/typescript/src/cartography/vectortiles/`, `packages/typescript/src/style/vectorstyle.ts` (the other jobs' styles), `crates/domain/layers/src/vector_tiles/drawn.rs` | `isard-layers::vector_tiles`; the rules in `isard-data::style` |
| change the labels | `crates/domain/layers/src/labels/api.rs` (the public API), `packages/typescript/src/cartography/symbols.ts`, `crates/domain/layers/src/labels/placement.rs` and `placement/` | what to label in `isard-layers::labels`; SDF text and collisions in `isard-graphic-engine` |
| read a new 3D Tiles format or extension | `crates/domain/layers/src/city/tiles3d/content/` (the content), `crates/domain/layers/src/city/tiles3d/tileset.rs` and `source.rs` (the tileset and its tree) | `isard-layers::city::tiles3d`; glTF, Draco, KTX2 in `isard-graphic-engine::formats` |
| change point clouds | `crates/domain/layers/src/lidar/`, `packages/typescript/src/lidar/` | `isard-layers::lidar` |
| change the camera, a flat view, the tiles in view | `crates/domain/map/src/camera.rs`, `camera/tiles.rs` | `isard-map::camera`; the tiles in view in the `SpatialTree` (`isard-graphic-engine::spatial`, `streaming`) |
| draw a new layer over the ground | its state and draw lists in `crates/domain/layers/src/<trade>/`, its material in `crates/technique/graphic-engine/src/renderer/material.rs`, its WGSL in `crates/technique/graphic-engine/src/shaders/`, its page API in `legacy/crates/renderers/wgpu/src/render/layers/` | its data type in `isard-layers`; its drawing in `isard-graphic-engine::scene` and `renderer` |
| add a public option, setter or getter | declared in Rust and generated (`bun run api`; the skill `generated-api`) | the same |
| move work off the main thread | a worker's job (`packages/typescript/src/workers/`, the skill `add-a-worker-message`) or a module of `bindings/` | the `Tasks` port of `isard-system` |

## Rules the crates follow

Those of [where the domain code lives](../docs/contribute/domain.md) and of [CONTRIBUTING.md](../CONTRIBUTING.md) (Cargo's
layout, the tests inline, every `unsafe` justified), and:

- Visibility says who reads an item: `pub(super)` its parent module only (the parts of a folder), `pub(crate)` the
  rest of the crate, `pub` what leaves it. A module is `foo.rs` next to its `foo/` folder, never a `mod.rs`.
- Errors are `Result<_, String>` inside the crates, a `JsValue` at the boundary with JavaScript (`#[wasm_bindgen]`
  methods); a layer that cannot load says so in the console (`isard_system::platform::warn`) rather than failing the
  frame.
- Anything read from the network is checked before it is used or allocated: a malformed tile or file is an error,
  never a panic (the decoders are fuzzed, see [`fuzz/`](../fuzz/README.md)).
- f64 on the CPU, f32 relative to the camera on the GPU: centimetres at any zoom.
- In `renderers/wgpu`, a render module's JavaScript bindings (its `#[wasm_bindgen] impl Engine` block) go in its own
  `bindings.rs` once the module is a folder; the shaders are the graphic engine's
  (`technique/graphic-engine/src/shaders/`), the uniforms a `#[repr(C)]` struct written whole.
