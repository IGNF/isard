# Technique crates

How to draw or compute, without knowing what a map is: no longitude, no date, no data format, no MapLibre style. A
technique crate depends only on the technique and the systems (`scripts/lint/dependency-rule.ts`); it receives values
from the domain (a light direction, a delta, typed arrays), never imports it.

- [`graphic-engine`](graphic-engine/) (`isard-graphic-engine`): the engine: the generic formats (`formats`), the
  geometry made ready for the GPU (`scene`), the renderer's draw lists, materials and frame graph (`renderer`), the
  WGSL of every module (`shaders`), the one tree of every hierarchical source (`spatial`) and its traversal
  (`streaming`).
- [`data`](data/) (`isard-data`): the data the engine draws, with their style: the features in columns, grids, zip
  entries and the style of each feature, a named layout per primitive (`style`).

The target architecture, with the shared notions: [the target architecture](../../docs/contribute/target.md).
