# Technique crates

How to draw or compute, without knowing what a map is: no longitude, no date, no data format, no MapLibre style. A
technique crate depends only on the technique and the systems (`scripts/lint/dependency-rule.ts`); it receives values
from the domain (a light direction, a delta, typed arrays), never imports it.

- [`graphic-engine`](graphic-engine/) (`isard-graphic-engine`): the engine, today its generic formats (`formats`: the
  protobuf reader of the vector tiles and the glyphs) and the packing of a vector tile's styles into texels
  (`renderer`); the rest of it as it is ported.

- [`data`](data/) (`isard-data`): the data the engine draws, with their style; today the style of each feature of a
  vector tile, a named layout per primitive (`style`).

The rest of `isard-data` (the features in columns, grids, the style's rules and `Binding`) comes here as it is
ported, see [the target architecture](../../docs/contribute/target.md).
