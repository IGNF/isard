# isard-layers

> **The data types the map displays, and their sources.** What to show and by which rules; the engine
> (`isard-graphic-engine`) draws them. Pure Rust: no GPU, no browser, no I/O.

```sh
cargo test -p isard-layers      # the unit tests, the MVT reader against @mapbox/vector-tile (tests/mvt.rs), the style
                                # against MapLibre's (tests/maplibre_style.rs), a tile's styles (tests/vector_tile_styles.rs),
                                # a tile's geometry (tests/vector_tile_geometry.rs)
cargo bench -p isard-layers     # what reading and styling a city's, a mountain's and the world's tile costs
```

| Module | |
|---|---|
| `vector_tiles::mvt` | a Mapbox Vector Tile (MVT 2.1) read into columns, the one reader of isard: the SDK's basemap workers through the vector tiles module (`isard_vector_tiles_bg.wasm`, `bindings/vector-tiles`), the native application and the LiDAR HD index alike |
| `vector_tiles::styles` | the styles of a tile's features as `vectors()` draws them, style layer after style layer (its filter at the whole zooms the tile is drawn over, overzoom, the 3D buildings' places left out, the landmarks), for the workers and the native application alike |
| `vector_tiles::cut` | a tile's styled features cut to the tile in Mercator: polygons ring by ring with their roofs, lines simplified, circles, backgrounds; past the source's deepest level from its tile there (overzoom, `vector_tiles::source`) |
| `vector_tiles::mesh` | a cut tile made ready for the GPU: fills triangulated sublayer by sublayer, lines in pieces, buildings extruded (`city::extrusion`) |
| `vector_tiles::source` | the source's tiles as the quadtree `graphic-engine::streaming` traverses (`VectorTileSource`: four children a tile down to the deepest level, content from the source's first level, a level's error its size over 724 pixels; a tile's key its level, column and row), and a tile past the source's deepest level cut from its tile there (overzoom) |
| `vector_tiles::pick` | a picked feature of a vector tile read alone from its source tile's MVT bytes, kept once per source tile on the engine's side (as MapLibre does): its properties, its style layer and source layer; no copy of the properties kept per tile |
| `vector_tiles::prepare` | the task that prepares a tile for the engine in one call (read, styled, cut, made ready for the GPU): the basemap workers' and the native application's |
| `maplibre_style` | a MapLibre style's layers, their expressions, legacy functions and filters compiled once and evaluated as MapLibre evaluates them, translated into the style of each feature's primitive (`isard-data::style`) |
| `city` | which buildings are landmarks (a point of interest in them, and their parts), the roof OpenStreetMap's `roof:shape` says, the buildings extruded with their roofs (`city::extrusion`) |
| `coordinate_grids` | the MGRS grid (`mgrs`) and a projected CRS's grid (`crs`): a view's lines and labels, made with `isard-geodesy`'s projections and squares; the SDK's `addMgrsGrid` and `addCrsGrid` through the geodesy module (`bindings/geodesy`), checked against `tests/fixtures/coordinate-grids.json` |

The other modules of the target (`labels`, `lidar`, `fields`, `imagery`, `backdrop`, `relief`, `feature_layers`,
`xyz`, the rest of `city`) come here as they are ported: see [the target architecture](../../../docs/contribute/target.md).

## Checked against the reference

`tests/fixtures/mvt.json` holds what `@mapbox/vector-tile` (MapLibre GL JS's reader) reads of recorded tiles (Paris
from OpenFreeMap and PLAN IGN, the Alps, the world, a German OGC API, the LiDAR HD index) and of small tiles written
for the edges. It is made by `bun scripts/test/mvt-fixture.ts`, never by hand, and read by `tests/mvt.rs` and by the
SDK's `packages/typescript/test/data/mvt.test.ts`. A malformed tile is isard's own rule: an error for the whole tile.

`tests/fixtures/maplibre-style.json` holds what `@maplibre/maplibre-gl-style-spec` (MapLibre GL JS's own evaluation)
gives of expressions and filters written for the edges and of the values and filters of recorded styles (Liberty,
Positron, PLAN IGN) on features of recorded tiles. It is made by `bun scripts/test/maplibre-style-fixture.ts` and read
by `tests/maplibre_style.rs` and by the SDK's `packages/typescript/test/style/vectorstyle.test.ts` (the evaluation its
other jobs still run, its differences listed). `tests/fixtures/vector-tile-styles.json` holds the texels the former
TypeScript evaluation gave the features of recorded tiles: `tests/vector_tile_styles.rs` checks that the Rust one
gives them again. `tests/fixtures/vector-tile-geometry.json` holds what the former TypeScript cut and the tessellation
gave the engine for recorded tiles (each array's length, a hash of its bytes, its sum), at their level and past it:
`tests/vector_tile_geometry.rs` and the SDK's `packages/typescript/test/decoding/vector-tile-geometry.test.ts` check
that the task gives them again, bit for bit but for one difference they state (the roofs' metres from
`isard-geodesy`).
