# isard-layers

> **The data types the map displays, and their sources.** What to show and by which rules; the engine
> (`isard-graphic-engine`) draws them. Pure Rust: no GPU, no browser, no I/O.

```sh
cargo test -p isard-layers      # the unit tests, and the MVT reader against @mapbox/vector-tile (tests/mvt.rs)
cargo bench -p isard-layers     # what reading a city's, a mountain's and the world's tile costs
```

| Module | |
|---|---|
| `vector_tiles::mvt` | a Mapbox Vector Tile (MVT 2.1) read into columns, the one reader of isard: the SDK's basemap workers through the vector tiles module (`isard_vector_tiles_bg.wasm`, `legacy/crates/core/src/module.rs`), the native application and the LiDAR HD index alike |

The other modules of the target (`maplibre_style`, `labels`, `city`, `lidar`, `fields`, `imagery`, `backdrop`,
`relief`, `feature_layers`, `xyz`) come here as they are ported: see
[the target architecture](../../../docs/contribute/target.md).

## Checked against the reference

`tests/fixtures/mvt.json` holds what `@mapbox/vector-tile` (MapLibre GL JS's reader) reads of recorded tiles (Paris
from OpenFreeMap and PLAN IGN, the Alps, the world, a German OGC API, the LiDAR HD index) and of small tiles written
for the edges. It is made by `bun scripts/test/mvt-fixture.ts`, never by hand, and read by `tests/mvt.rs` and by the
SDK's `packages/typescript/test/data/mvt.test.ts`. A malformed tile is isard's own rule: an error for the whole tile.
