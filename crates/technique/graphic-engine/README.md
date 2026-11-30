# isard-graphic-engine

> **How isard draws and computes, without knowing what a map is.** No longitude, no date, no data format with a
> map's meaning, no MapLibre style: the domain crates set its parameters, it never imports them.

```sh
cargo test -p isard-graphic-engine
```

| Module | |
|---|---|
| `formats::protobuf` | the protobuf wire format read field by field, bounds-checked (the vector tiles of `isard-layers` and the glyph ranges read their messages with it) |
| `scene` | the geometry made ready for the GPU, without a GPU: polygons triangulated and cut along a grid with their prisms (`shapes`), lines cut into pieces sorted by square (`pieces`, `polylines`), rings and lines cut to a box (`clip`), lines simplified (`simplify`) |
| `renderer` | today a vector tile's features' styles (`isard-data::style`) packed into the texels the vector tiles' shaders read, their patterns at the places the page gave them in the icon atlas |

Its other modules (`spatial`, `streaming`, the rest of `scene` and of `renderer`, `shaders`, `time`, and the other generic formats:
glTF, meshopt, Draco, KTX2, Basis, SQLite) come here as they are ported: see
[the target architecture](../../../docs/contribute/target.md).
