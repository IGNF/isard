# The Rust crates

isard's core is a Rust workspace (`Cargo.toml` at the root) compiled to WebAssembly. The TypeScript package
(`packages/typescript`) loads the modules it builds and drives them; the [architecture](../docs/architecture.md) shows how
the two sides work together. The same domain computations also run natively, before the map, in a command line
(`cli`).

```mermaid
flowchart TB
  subgraph base["The map: every page loads it"]
    engine["<b>engine-wgpu</b><br/>the engine: WebGPU or WebGL2<br/><i>wasm32 only</i>"]
    core["<b>core</b><br/>camera, flat views, tiles in view,<br/>labels, polygons and lines,<br/>the tiles' loading state"]
  end
  geodesy["<b>geodesy</b><br/>ellipsoids, geoid, projections,<br/>convergence, ECEF and ENU"]
  cli["<b>cli</b><br/>the command line: data<br/>prepared before the map<br/><i>native</i>"]
  subgraph addons["Add-ons: a format each, decoded in workers, loaded with its first layer"]
    tiles3d["<b>tiles3d</b><br/>3D Tiles: tree, traversal, decoding"]
    pointcloud["<b>pointcloud</b><br/>COPC, EPT, Potree: octree, traversal, LAZ"]
    grid["<b>grid</b><br/>GRIB2 and NetCDF → grids"]
  end
  engine --> core
  engine --> tiles3d
  engine --> pointcloud
  tiles3d --> core
  tiles3d --> pointcloud
  pointcloud --> core
  core --> geodesy
  cli --> geodesy
```

| Crate | Package | In one line | Browser |
|---|---|---|---|
| [`geodesy`](geodesy/) | `isard-geodesy` | the domain computations: the bodies' ellipsoids, ECEF and east-north-up frames, the French geoid, the built-in projections forward and inverse with their convergence and scale factor, attitudes turned to true north; the SDK's built-in CRSs through its module (feature `module`) | no |
| [`core`](core/) | `isard-core` | where things are, and what the GPU gets from them: camera and its flat views, tiles in view, labels, polygons and lines | no |
| [`tiles3d`](tiles3d/) | `isard-tiles3d` | the 3D Tiles tree, its traversal, the decoding of b3dm, pnts, glb (meshopt, Gaussian splats) | no |
| [`pointcloud`](pointcloud/) | `isard-pointcloud` | COPC point clouds: header, octree hierarchy, traversal, LAZ chunks | no |
| [`engine-wgpu`](engine-wgpu/) | `isard-wgpu` | the engine exported to JavaScript, on wgpu (WebGPU, or its WebGL2 fallback): the ground, the layers, the passes, picking | yes |
| [`grid`](grid/) | `isard-grid` | GRIB2 and NetCDF files read into grids (a model's wind), the wind through a city's streets | no |
| [`cli`](cli/) | `isard-cli` | the command line `isard`: GeoJSON and GeoTIFF reprojected, altitudes to ellipsoidal heights and back, panorama attitudes to true north, the projections checked against PROJ | no (native) |

`geodesy` and `grid` depend on nothing of the others; `core`, `tiles3d`, `pointcloud`, `engine-wgpu` and `cli` on
`geodesy`. Nothing depends on `engine-wgpu` or `cli`. Every crate but `engine-wgpu` and `cli` is pure Rust: no GPU, no
browser, no I/O, tested natively; `cli` is their I/O for a machine, files in and out.

## The base and the add-ons

Two crates are the map itself: `core`, where things are and what the GPU gets from them, and `engine-wgpu`, which
draws them. Every page loads them, as `isard_webgpu_bg.wasm` (or the WebGL2 fallback's module).

The three others each read a family of formats, and are add-ons in what a page loads: their decoding runs in the
workers, from a module of its own (the next section), loaded with the first layer that needs it. A map without 3D
Tiles, point clouds or grids never downloads them.

What the engine keeps of them, and what they would need to stand on their own:

| Add-on | In the engine | On its own |
|---|---|---|
| `grid` | nothing: the workers read the grids, and the page hands them to the engine as any field (a flow layer's wind) | depends on no other crate; a pure Rust GRIB2 (CCSDS packing included) and classic NetCDF reader, but for `street` (the wind through a city's streets, isard's own) |
| `tiles3d` | the tree and its traversal (on the main thread), the glTF decoder of the models layer (`addModel`) and of the tiles decoded without workers; the engine meets 3D Tiles in its 3D Tiles layer, the models layer and the draping over 3D tiles | depends on `core` (the camera, the tiles' loading state) and `pointcloud` (pnts) |
| `pointcloud` | the octree traversal (on the main thread) | depends on `core` (the camera, the tiles' loading state) |

The loading state of the tiles of a tree and the GPU memory budget the layers share are in `core` (`loading`), not in
an add-on: the engine's frame and its vector layers use them too. `tiles3d` and `pointcloud` linked into the engine,
with its 3D Tiles and point cloud layers and their shaders, weigh about a fifth of the WebGPU module (measured on
2026-11-18, some 530 KB of 2.65 MB of code and data before `wasm-opt`): a build of the engine without them is possible
behind cargo features, but none is shipped, since the npm package carries one engine.

All crates are `publish = false`: none is a library with a stable API yet. `grid` is the nearest to one.

## The eight modules

`bun run build` (`scripts/build.ts`) compiles the crates to eight WebAssembly modules. Each module is loaded only when
it is needed, by the page or by its workers:

```mermaid
flowchart LR
  subgraph page["The page (main thread)"]
    webgpu["isard_webgpu_bg.wasm<br/><i>engine-wgpu</i>"]
    webgl2["isard_webgl2_bg.wasm<br/><i>engine-wgpu + webgl</i>"]
  end
  subgraph decoding["Decoding workers"]
    t3d["isard_tiles3d_bg.wasm<br/><i>tiles3d + module</i>"]
    sog["isard_sog_bg.wasm<br/><i>tiles3d + module + sog</i>"]
    pts["isard_points_bg.wasm<br/><i>pointcloud + module</i>"]
  end
  subgraph basemap["Basemap workers"]
    tessm["isard_tess_bg.wasm<br/><i>core + module</i>"]
    gridm["isard_grid_bg.wasm<br/><i>grid + module</i>"]
  end
  webgpu -. "no WebGPU in the browser" .-> webgl2
```

| Module | Built from | Loaded |
|---|---|---|
| `isard_webgpu_bg.wasm` | `engine-wgpu` | by every map where the browser has WebGPU |
| `isard_webgl2_bg.wasm` | `engine-wgpu` with `webgl` | instead, where the browser has no WebGPU |
| `isard_points_bg.wasm` | `pointcloud` with `module` | by the decoding workers, with the first point cloud |
| `isard_potree_bg.wasm` | `pointcloud` with `module` and `brotli` | by the decoding workers, with the first BROTLI Potree node |
| `isard_tiles3d_bg.wasm` | `tiles3d` with `module` | by the decoding workers, with the first tile of a 3D Tiles layer or a model |
| `isard_sog_bg.wasm` | `tiles3d` with `module` and `sog` | by the decoding workers, with the first SOG file of splats (`addSplats`): the 3D Tiles module and a WebP decoder |
| `isard_tess_bg.wasm` | `core` + `module` | by the basemap workers, with the first vector tile drawn as geometry |
| `isard_grid_bg.wasm` | `grid` with `module` | by the basemap workers, with the first file `map.readGrids` reads or the first `streetWind` |

Each module's gzipped size has a budget in `scripts/size.ts`, and the build fails when a module goes over its budget.

## Where to start

| I want to… | Look in |
|---|---|
| draw a new layer over the ground | `engine-wgpu/src/render/`: one module per layer, implementing `layer::Layer`, its shaders in `.wgsl` files next to it (see [its README](engine-wgpu/README.md)); its pure geometry in `core` (as `isard_core::mesh::shapes` for fills, `isard_core::mesh::pieces` for lines) |
| change a projection, the geoid, the convergence | `geodesy/src/projection/`, `geodesy/src/geoid.rs`; checked against PROJ by `tests/fixtures/crs.json` (`cargo run -p isard-cli -- proj-check`) |
| change the camera, a flat view, the tiles in view | `core/src/view/camera.rs`, `core/src/view/camera/plane.rs`, `core/src/view/tiles.rs` |
| read a new 3D Tiles format or extension | `tiles3d/src/decode/` (the content), `tiles3d/src/tileset/` (the tree) |
| move work off the main thread | write it in `core` (or `pointcloud`), call it from the engine and from a module behind a `module` feature, as `core` does for the vector tiles |
| read a new file format from the network | its crate, bounds-checked, and a [fuzz target](../fuzz/README.md) |

## Rules the crates follow

- What needs neither the GPU nor the browser goes into `geodesy`, `core`, `tiles3d`, `pointcloud` or `grid`, without
  I/O: tested natively, fast to iterate on. A domain computation (geodesy, projections, orientation) goes into
  `geodesy`, where the map and the command line share it. `engine-wgpu` is built for `wasm32` only, `cli` natively.
- In `engine-wgpu`, a render module's JavaScript bindings (its `#[wasm_bindgen] impl Engine` block) go in its own
  `bindings.rs` once the module is a folder (`render/vectors/`, `render/tiles3d/`…), its shaders in `.wgsl` files
  (the shared WGSL: `view.wgsl`, `overlay.wgsl`, `table.rs`'s, prepended), its uniforms a `#[repr(C)]` struct written
  whole. `Engine`'s own methods are grouped by concern in `engine/` (`camera`, `settings`, `frame`, `pick`, `scene`…),
  `engine.rs` keeping the struct, its constructor and its layers. A module is `foo.rs` next to its `foo/` folder, never a `mod.rs`.
- Visibility says who reads an item: `pub(super)` its parent module only (the parts of a folder), `pub(crate)` the
  rest of the crate, `pub` what leaves it (the API exported to JavaScript, the library crates' items).
- Errors are `Result<_, String>` inside the crates, a `JsValue` at the boundary with JavaScript (`#[wasm_bindgen]`
  methods); a layer that cannot load says so in the console (`js::warn`, `js::error`) rather than failing the frame.
- Anything read from the network is checked before it is used or allocated: a malformed tile or file is an error,
  never a panic (the decoders are fuzzed, see [`fuzz/`](../fuzz/README.md)).
- f64 on the CPU, f32 relative to the camera on the GPU: centimetres at any zoom.
- Every `unsafe` block says why it is sound in a `// SAFETY:` comment.

## Commands

```sh
cargo test                                   # every crate, natively
cargo test -p isard-core                      # one crate
cargo run --release -p isard-cli -- help      # the command line
cargo bench -p isard-core                     # benchmarks: core, tiles3d
cargo clippy --all-targets -- -D warnings    # as the CI runs it (bun run lint runs the wasm targets too)
cargo clippy -p isard-wgpu --target wasm32-unknown-unknown -- -D warnings   # the engine (also --no-default-features --features webgl)
bun run build                                # the eight modules, their bindings, the package
```

The toolchain is pinned by `rust-toolchain.toml` (rustup installs it with the `wasm32-unknown-unknown` target);
`wasm-bindgen-cli` must be the version of the `wasm-bindgen` crate in `Cargo.lock`. See
[Develop and release](../docs/guide/develop.md).
