# Technique crates

How to draw or compute, without knowing the map's rules: no reference system, no service, no date, no data format with a
map's meaning, no MapLibre style. The space drawn in is known: the Web Mercator square and ECEF. Two modules hold
longitudes and latitudes, the axes of their data: the grids of values (`isard-data::grids`) and the particles carried by
them (`isard-graphic-engine::scene::flow`). Why: `docs/contribute/decisions.md`, "The criterion". A technique crate depends only on the technique and the systems (`scripts/lint/dependency-rule.ts`); it receives values
from the domain (a light direction, a delta, typed arrays), never imports it.

- [`graphic-engine`](graphic-engine/) (`isard-graphic-engine`): the engine: the generic formats (`formats`), the
  geometry made ready for the GPU (`scene`), the renderer's draw lists, materials and frame graph (`renderer`), the
  WGSL of every module (`shaders`), the one tree of every hierarchical source (`spatial`) and its traversal
  (`streaming`).
- [`data`](data/) (`isard-data`): the data the engine draws, with their style: the features in columns, grids, zip
  entries and the style of each feature, a named layout per primitive (`style`).

Why this level is apart: [the architecture decisions](../../docs/contribute/decisions.md).
