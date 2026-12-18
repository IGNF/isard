# isard-core

> **Where things are, and what the GPU gets from them.** No GPU, no browser, no I/O: the engine and the format crates
> stand on it, and all of it is tested natively. Its base serves every trade; each trade's own computations live in a
> folder of their own. The domain computations it places things by (the bodies' ellipsoids, the geoid, the
> projections) are [`isard-geodesy`](../../../crates/domain/geodesy/)'s.

```mermaid
flowchart LR
  page["The page's data<br/>camera, GeoJSON, labels, styles"] --> core
  subgraph core["isard-core (f64)"]
    base["the base<br/>view · loading · raster · draw · pick · style"]
    trades["the trades<br/>cartography · relief · city · analysis · data"]
    trades --> base
  end
  geodesy["isard-geodesy<br/>ellipsoids · geoid · projections"] --> core
  core --> gpu["renderers/wgpu<br/>f32 relative to the camera"]
  core --> workers["its vector tiles module (feature module),<br/>in the basemap workers"]
```

```sh
cargo test -p isard-core      # the unit tests and the acceptance tests (tests/)
cargo bench -p isard-core     # the benchmarks (benches/core.rs)
```

## The base

What every trade uses, at the crate's top level. It never uses a trade's folder.

| Module            |                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| ----------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `view::tiles`     | the tiles in view: a quadtree walk against the frustum and the horizon, finer near the eye, coarser toward the horizon; `TileId`, `Selected`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| `view::sun`       | the sun over the local frame: its direction, the colors of its light and shadows, the view its shadow map is drawn with                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| `view::cube`      | the six views of a cube round a point (the viewshed's, a probe looking down)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| `loading`         | the loading state of the tiles of the layers loaded by tree (3D Tiles, point clouds), its counts kept as the states change, the requests of a frame; the GPU memory budget those layers share, and what to unload past it                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| `raster`          | the pool of the raster tiles, in the base because the ground's imagery, the relief and the layers draped on it share it: which tile is in which slot and what to draw and load each frame (`cache`), a tile's URL and the coarse copy of its altitudes on the CPU (`data`), what a layer's mask leaves of a tile (`mask`), the page table of a pool over an extent and the rows a 3D tile is draped by (`page`)                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| `draw`            | what the renderer's draw lists (`isard_graphic_engine::renderer`) take from the camera and the tiles, which the renderer does not know: the page's effects over the frame (`draw::effect`); a layer's anchor over the ground is `isard_graphic_engine::renderer::overlay`. The draw lists, the materials, the frame's graph, the compute kernels and the custom materials are `isard_graphic_engine::renderer`'s, the WGSL `isard_graphic_engine::shaders`', the GPU's memory port `isard_rhi::memory` |
| `pick`            | what is under a screen point, from the pixels of a picking pass read back around it                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |

## The trades

One folder each, named as the trade is in the engine and in the SDK. A trade uses the base and the trades it
declares (`scripts/lint/trades.json`), never in a cycle.

| Folder         |                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    | Uses                                                          |
| -------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------- |
| `cartography/` | the basemaps: a vector tile's fills, lines and buildings (`vector_tiles`, also run by the vector tiles module: `module`, feature `module`; the tiles in view; a source tile's polygons cut to the tile drawn, `vector_tiles::cut`), what a layer of vector tiles keeps (`vector_layer`), the labels (`symbols`: `build`, `placement`, `collision`), the glyph ranges read and a label's text shaped for a native host (`glyphs`), a projected plane's own tiling (`grid`: the Géoplateforme's Lambert-93 pyramids) and the window of a raster in it over a tile of the ground (`window`), both for the rasters in another grid (#316, not yet drawn by the engine) | `city` (the buildings' blocks); `isard-graphic-engine` (the glyphs' protobuf) |
| `relief/`      | the altitudes of an elevation tile cleaned of the server's no-data and raised to the ellipsoid by the geoid, the levels a relief shows at on each body                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |                                                               |
| `city/`        | polygons extruded into blocks with their roofs (`extrusion`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |                                                               |
| `analysis/`    | what can be seen from points (`viewshed`), lines of sight (`sight`), the clipping volume in a view's frame (`clip`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |                                                               |
| `data/`        | URLs resolved against their document's (`url`); the Mapbox Vector Tiles are read by `isard-layers` (`crates/domain/layers`), for the workers and a native host alike | |

The relief's tiles share the pool with the imagery's: the pool is the base's (`raster`), the altitudes the relief's.
The weather's particles are in [`isard-graphic-engine`](../../../crates/technique/graphic-engine/) (`scene::flow`), the 3D Tiles in
[`isard-layers`](../../../crates/domain/layers/) (`city::tiles3d`), the point clouds in [`isard-layers`](../../../crates/domain/layers/) (`lidar`): crates of their own because each is a
WebAssembly module loaded only by the maps that use it.

## Its layout, and why

- **One crate, folders by trade.** Every trade's code is linked into one WebAssembly binary with the engine; a crate
  per trade would cost nothing at run time but split the base's types across crates for no gain. A trade's folder
  holds its sources and their unit tests, so whoever works on it finds all of it in one place, under the same name as
  in the engine and in the SDK.
- **The base stays the base.** It holds only what every trade uses; a computation one trade uses goes into that
  trade's folder. `scripts/lint/trades.ts` (in `bun run lint`) checks that a folder uses only the trades it declares, and
  that the folders are those of the table in [the domain's page](../../../docs/contribute/domain.md).
- **Pure: no GPU, no browser, no I/O.** Neither wgpu nor web-sys, js-sys or wasm-bindgen, but behind the `module`
  feature (`scripts/lint/dependency-rule.ts`): the renderer can be replaced without touching where things are, and every
  computation is tested natively in milliseconds.
- **Cargo's layout.** `src/`: the code, each module's unit tests inline at its end (they see its private items);
  `tests/`: the acceptance tests, through the public API (`tests/vector_tiles_in_view.rs`: the tiles
  in view against `tests/fixtures/vector-tiles-in-view.json`); `benches/`: the benchmarks. No data file in `src/`
  (`scripts/lint/crate-layout.ts`).

## One rule: f64 here, f32 on the GPU

Positions stay in f64 everywhere in this crate. The engine turns them into f32 relative to the camera only when it
uploads them: centimetres at any zoom.

The trades, the base and the rules for the whole repository: [where the domain code lives](../../../docs/contribute/domain.md).
