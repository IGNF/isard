# The Rust crates

isard's core is a Rust workspace (`Cargo.toml` at the root) compiled to WebAssembly. The TypeScript package
(`packages/isard`) loads the modules it builds and drives them; the [architecture](../docs/architecture.md) shows how
the two sides work together.

| Crate | Package | What it holds | WebGL, browser |
|---|---|---|---|
| [`geo`](geo/) | `isard-geo` | camera and projections, bodies and geoid, tile selection, label placement, polygons and lines made ready for the GPU | no |
| [`tiles3d`](tiles3d/) | `isard-tiles3d` | the 3D Tiles tree, its traversal, the decoding of b3dm, pnts, glb | no |
| [`pointcloud`](pointcloud/) | `isard-pointcloud` | COPC point clouds: header, octree hierarchy, traversal, LAZ chunks | no |
| [`engine`](engine/) | `isard` | the engine exported to JavaScript: the ground, the layers, the passes, picking | yes |
| [`tess`](tess/) | `isard-tess` | the tessellation module run by the basemap workers | no |
| [`grid`](grid/) | `isard-grid` | GRIB2 and NetCDF files read into grids (a model's wind), the grid module of the basemap workers | no |

- `engine` → `geo`; with its `tiles3d` feature (on by default) → `tiles3d`, `pointcloud`
- `tiles3d`, `pointcloud`, `tess` → `geo`

`grid` depends on nothing of the others. Nothing depends on `engine`.

## The six modules

`bun run build` (`scripts/build.ts`) compiles the crates to six WebAssembly modules, each loaded only when needed:

| Module | Built from | Loaded |
|---|---|---|
| `isard_core_bg.wasm` | `engine` without its `tiles3d` feature | first, by every map |
| `isard_bg.wasm` | `engine` with `tiles3d` | when a 3D Tiles layer, a model, a point cloud or panoramas are added |
| `isard_points_bg.wasm` | `pointcloud` with `module` | by the decoding workers, with the first point cloud |
| `isard_tiles3d_bg.wasm` | `tiles3d` with `module` | by the decoding workers, with the first tile of a 3D Tiles layer or a model |
| `isard_tess_bg.wasm` | `tess` | by the basemap workers, with the first vector tile drawn as geometry |
| `isard_grid_bg.wasm` | `grid` with `module` | by the basemap workers, with the first file `map.readGrids` reads or the first `streetWind` |

Their gzipped sizes have budgets (`scripts/size.ts`): a build over one fails.

## Where to start

- **A new layer drawn over the ground**: `engine/src/render/` (one module per layer, implementing `layer::Layer`; the
  other modules there are the ground pass and what the layers share, see `render.rs`), its pure geometry in `geo` if
  it needs no WebGL (as `geo::mesh::shapes` for fills, `geo::mesh::pieces` for lines).
- **The camera, a projection, the tiles in view**: `geo/src/view/camera.rs`, `geo/src/view/tiles.rs`.
- **A 3D Tiles format or extension**: `tiles3d/src/decode/` (content), `tiles3d/src/tileset/` (the tree).
- **Something the workers should do instead of the main thread**: write it in `geo` (or `pointcloud`), call it from
  the engine and from a small module of its own, as `tess` does for the vector tiles.

## Rules the crates follow

- What needs neither WebGL nor the browser goes into `geo`, `tiles3d`, `pointcloud` or `grid`, without I/O: tested natively,
  fast to iterate on. `engine` keeps its WebGL and browser calls apart from its logic (`cfg(target_arch = "wasm32")`
  in `render::gl`), so that it is tested natively too.
- In `engine`, a render module's JavaScript bindings (its `#[wasm_bindgen] impl Engine` block) go in its own
  `bindings.rs` once the module is a folder (`render/vectors/`, `render/tiles3d/`, `render/symbols/`…), its shaders in
  `shaders.rs`, built with `gl::vertex_shader` and `gl::fragment_shader` (the version, the precision and the shared
  GLSL: `pick_color`, `table_texel`…), its uniforms a `gl::uniform_struct!` read by name. `Engine`'s own methods are
  grouped by concern in `engine/` (`camera`, `settings`, `frame`, `pick`, `shadows`…), `engine.rs` keeping the struct,
  its constructor, its layers and `Drop`. A module is `foo.rs` next to its `foo/` folder, never a `mod.rs`.
- Visibility says who reads an item: `pub(super)` its parent module only (the parts of a folder), `pub(crate)` the
  rest of the crate, `pub` what leaves it (the API exported to JavaScript, the library crates' items).
- Errors are `Result<_, String>` inside the crates, a `JsValue` at the boundary with JavaScript (`#[wasm_bindgen]`
  methods); a layer that cannot load says so in the console (`js::warn`, `js::error`) rather than failing the frame.
- Anything read from the network is checked before it is used or allocated: a malformed tile or file is an error,
  never a panic (the decoders are fuzzed, see `fuzz/`).
- f64 on the CPU, f32 relative to the camera on the GPU: centimetres at any zoom.
- Every `unsafe` block (WebGL calls) says why it is sound in a `// SAFETY:` comment.

## Commands

```sh
cargo test                                   # every crate, natively
cargo test -p isard-geo                      # one crate
cargo test -p isard --no-default-features    # the engine without 3D Tiles
cargo bench -p isard-geo                     # benchmarks: geo, tiles3d, engine (raster)
cargo clippy --all-targets -- -D warnings    # as the CI runs it (bun run lint runs the wasm targets too)
bun run build                                # the five modules, their bindings, the package
```

The toolchain is pinned by `rust-toolchain.toml` (rustup installs it with the `wasm32-unknown-unknown` target);
`wasm-bindgen-cli` must be the version of the `wasm-bindgen` crate in `Cargo.lock`. See
[Develop and release](../docs/guide/develop.md).
