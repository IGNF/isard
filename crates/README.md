# The Rust crates

isard's core is a Rust workspace (`Cargo.toml` at the root) compiled to WebAssembly. The TypeScript package
(`packages/typescript`) loads the modules it builds and drives them; the [architecture](../docs/architecture.md) shows how
the two sides work together.

```mermaid
flowchart TB
  subgraph browser["Needs the browser and the GPU (wasm32 only)"]
    engine["<b>engine-wgpu</b><br/>the engine: WebGPU or WebGL2"]
  end
  subgraph pure["Pure Rust: no GPU, no I/O, tested natively"]
    tiles3d["<b>tiles3d</b><br/>3D Tiles: tree, traversal, decoding"]
    pointcloud["<b>pointcloud</b><br/>COPC: octree, traversal, LAZ"]
    tess["<b>tess</b><br/>vector tiles → GPU geometry"]
    geo["<b>geo</b><br/>camera, projections, tiles in view,<br/>labels, polygons and lines"]
    grid["<b>grid</b><br/>GRIB2 and NetCDF → grids"]
  end
  engine --> geo
  engine --> tiles3d
  engine --> pointcloud
  tiles3d --> geo
  pointcloud --> geo
  tess --> geo
```

| Crate | Package | In one line | Browser |
|---|---|---|---|
| [`core`](core/) | `isard-core` | where things are, and what the GPU gets from them: camera, projections, bodies and geoid, tiles in view, labels, polygons and lines | no |
| [`tiles3d`](tiles3d/) | `isard-tiles3d` | the 3D Tiles tree, its traversal, the decoding of b3dm, pnts, glb (meshopt, Gaussian splats) | no |
| [`pointcloud`](pointcloud/) | `isard-pointcloud` | COPC point clouds: header, octree hierarchy, traversal, LAZ chunks | no |
| [`engine-wgpu`](engine-wgpu/) | `isard-wgpu` | the engine exported to JavaScript, on wgpu (WebGPU, or its WebGL2 fallback): the ground, the layers, the passes, picking | yes |
| [`tess`](tess/) | `isard-tess` | the tessellation module run by the basemap workers | no |
| [`grid`](grid/) | `isard-grid` | GRIB2 and NetCDF files read into grids (a model's wind), the wind through a city's streets | no |

`grid` depends on nothing of the others. Nothing depends on `engine-wgpu`.

## The seven modules

`bun run build` (`scripts/build.ts`) compiles the crates to seven WebAssembly modules. Each module is loaded only when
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
    tessm["isard_tess_bg.wasm<br/><i>tess</i>"]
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
| `isard_tess_bg.wasm` | `tess` | by the basemap workers, with the first vector tile drawn as geometry |
| `isard_grid_bg.wasm` | `grid` with `module` | by the basemap workers, with the first file `map.readGrids` reads or the first `streetWind` |

Each module's gzipped size has a budget in `scripts/size.ts`, and the build fails when a module goes over its budget.

## Where to start

| I want to… | Look in |
|---|---|
| draw a new layer over the ground | `engine-wgpu/src/render/`: one module per layer, implementing `layer::Layer`, its shaders in `.wgsl` files next to it (see [its README](engine-wgpu/README.md)); its pure geometry in `core` (as `isard_core::mesh::shapes` for fills, `isard_core::mesh::pieces` for lines) |
| change the camera, a projection, the tiles in view | `geo/src/view/camera.rs`, `geo/src/view/tiles.rs` |
| read a new 3D Tiles format or extension | `tiles3d/src/decode/` (the content), `tiles3d/src/tileset/` (the tree) |
| move work off the main thread | write it in `core` (or `pointcloud`), call it from the engine and from a small module of its own, as `tess` does for the vector tiles |
| read a new file format from the network | its crate, bounds-checked, and a [fuzz target](../fuzz/README.md) |

## Rules the crates follow

- What needs neither the GPU nor the browser goes into `core`, `tiles3d`, `pointcloud` or `grid`, without I/O: tested
  natively, fast to iterate on. `engine-wgpu` is built for `wasm32` only.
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
cargo bench -p isard-core                     # benchmarks: core, tiles3d
cargo clippy --all-targets -- -D warnings    # as the CI runs it (bun run lint runs the wasm targets too)
cargo clippy -p isard-wgpu --target wasm32-unknown-unknown -- -D warnings   # the engine (also --no-default-features --features webgl)
bun run build                                # the seven modules, their bindings, the package
```

The toolchain is pinned by `rust-toolchain.toml` (rustup installs it with the `wasm32-unknown-unknown` target);
`wasm-bindgen-cli` must be the version of the `wasm-bindgen` crate in `Cargo.lock`. See
[Develop and release](../docs/guide/develop.md).
