# Technique crates

How to draw or compute, without knowing what a map is: no longitude, no date, no data format, no MapLibre style. A
technique crate depends only on the technique and the systems (`scripts/lint/dependency-rule.ts`); it receives values
from the domain (a light direction, a delta, typed arrays), never imports it.

- [`graphic-engine`](graphic-engine/) (`isard-graphic-engine`): the engine, today its generic formats (`formats`: the
  protobuf reader of the vector tiles and the glyphs); the rest of it as it is ported.

The data with their style (`isard-data`) come here as they are ported, see
[the target architecture](../../docs/contribute/target.md).
