# isard-lidar

> **The former point cloud traversal, until slice 21.2 puts it on the streaming.** What is left of the point clouds'
> legacy crate: the octree hierarchy built from the hierarchy pages, the traversal choosing the nodes to draw and to
> load for a view, and what the engines' point cloud layers share apart from the GPU. The formats (LAS, LAZ, COPC,
> EPT, Potree, a node's vertices, the file's CRS, the files of a cloud cut in tiles, the default classes and ramp) are
> read in `isard-layers::lidar`; the workers' modules are built by `bindings/points` and `bindings/potree`.

```sh
cargo test -p isard-lidar     # the unit tests, and the characterization of the traversal and the decoding
```

## What is where

| Module | |
|---|---|
| `copc` | the octree a COPC, EPT or Potree hierarchy describes, loaded page by page (`isard_layers::lidar::copc` reads the pages) |
| `traversal` | the nodes to draw and to load for a view, by screen-space error within a point budget; one octree per file, for a cloud of many files |
| `stream` | what the engines' point cloud layers share apart from the GPU: the style, the rate of the requests, the nodes' grids |
| `style` | `isard_layers::lidar::style`'s classes and ramp, re-exported for the scene's point layer until it moves to the graphic engine |

`tests/`: the traversal and the hierarchy on the Paris COPC's pages (`traversal.rs`, `hierarchy.rs`), and the
characterization recorded before slice 21 (`selection.rs`, `decode.rs`, their fixtures in `tests/fixtures/`), all
reading `isard-layers`' `data/lidar/`.

## Its place, and why

- **Frozen**: fixes only, deleted by slice 21 ([the target architecture](../../../docs/contribute/target.md)).
- **What it uses.** `isard-core` (the tiles' loading state), `isard-map` (the camera), `isard-graphic-engine` (the
  view's frustum) and `isard-layers::lidar` (the formats); new code never imports it.
- **Pure: no GPU, no browser, no I/O.**

The trades and the rules for the whole repository: [where the domain code lives](../../../docs/contribute/domain.md).
