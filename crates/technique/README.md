# Technique crates

How to draw or compute, without knowing what a map is: no longitude, no date, no data format, no MapLibre style. A
technique crate depends only on the technique and the systems (`scripts/lint/dependency-rule.ts`); it receives values
from the domain (a light direction, a delta, typed arrays), never imports it.

None yet: the engine (`isard-graphic-engine`) and the data with their style (`isard-data`) come here as they are
ported, see [the target architecture](../../docs/contribute/target.md).
