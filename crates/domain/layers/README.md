# isard-layers

> **The data types the map displays, and their sources.** What to show and by which rules; the engine
> (`isard-graphic-engine`) draws them. Pure Rust: no GPU, no browser, no I/O.

```sh
cargo test -p isard-layers      # the unit tests, the MVT reader against @mapbox/vector-tile (tests/mvt.rs), the style
                                # against MapLibre's (tests/maplibre_style.rs), a tile's styles (tests/vector_tile_styles.rs)
cargo bench -p isard-layers     # what reading and styling a city's, a mountain's and the world's tile costs
```

| Module | |
|---|---|
| `vector_tiles::mvt` | a Mapbox Vector Tile (MVT 2.1) read into columns, the one reader of isard: the SDK's basemap workers through the vector tiles module (`isard_vector_tiles_bg.wasm`, `legacy/crates/core/src/module.rs`), the native application and the LiDAR HD index alike |
| `vector_tiles::styles` | the styles of a tile's features as `vectors()` draws them, style layer after style layer (its filter at the whole zooms the tile is drawn over, overzoom, the 3D buildings' places left out, the landmarks), for the workers and the native application alike |
| `maplibre_style` | a MapLibre style's layers, their expressions, legacy functions and filters compiled once and evaluated as MapLibre evaluates them, translated into the style of each feature's primitive (`isard-data::style`) |
| `city` | which buildings are landmarks (a point of interest in them, and their parts) |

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
gives them again.
