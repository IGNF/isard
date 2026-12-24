# isard-engine

> **The map without a GPU ([#538](https://github.com/IGNF/isard/issues/538)).** What every renderer drives: the
> camera and how it moves, the map's layers and their loading within the GPU's and the CPU cache's budgets, the frame
> prepared in its order, the API a host feeds the layers with, and what the map measures by drawing (its probes).
> `isard-wgpu` (in a browser and natively) and `isard-metal` (the native app's `--backend metal`) both run it.
>
> **Why apart from `isard-scene`.** The scene is pure: a layer's state and draws given what arrived, no I/O, tested in
> milliseconds. The engine is what makes things arrive: its host behind ports: `isard-system`'s for the clock, the
> tasks and the warnings, `host`'s own for a raster source's requests and decoded images, implemented by a browser
> (`host::web`, web-sys and js-sys on wasm32) and by a native app (`host::native`). It never touches a GPU: what it keeps there goes through the core's memory port
> (`isard_rhi::memory`). `scripts/lint/dependency-rule.ts` holds it to that (`GPU_FREE`).

```sh
cargo test -p isard-engine
```

## What is where

| Module       |                                                                                                                                         |
| ------------ | --------------------------------------------------------------------------------------------------------------------------------------- |
| `host`       | `isard-system`'s clock, tasks and console called for the platform built for; a raster source's requests, their abort, its tiles decoded: `host::web`, `host::native` |
| `map`        | the map's layers in their drawing order (`Slot`), the raster sources and the layers over the ground, kept within the map's budgets       |
| `layer`      | a layer as the engine holds it: what it tells of itself, its loading, what picking asks it on the CPU; a renderer's hooks go over it     |
| `api`        | what a host hands the layers (a vector tile's mesh, style layers, a feature layer's style) from flat arrays, and what the map tells back |
| `raster`     | raster tiles (WMTS, XYZ): a source's tiles loaded and kept, a stack of up to four drawn in one pass                                     |
| `symbols`    | the labels: the glyph and icon atlases, a symbol layer's labels and style, their placement                                              |
| `tiles3d`    | a 3D Tiles layer: its tileset loaded (meshes, points, external tilesets, splats), its draws listed for any backend                     |
| `models`     | a model layer held until the map holds its layers (`HeldModels`): the domain's layer beside its model on the GPU, the relief under its instances, its drape |
| `loading`    | the loading state of the layers loaded by tree (3D Tiles, point clouds), their downloads cancelled by the host's abort                 |
| `probe`      | what the map measures by drawing: the solid scene seen from a probe, read back a frame or two later (`Gpu::read`)                      |

A new host (a native app, a host's own 3D engine) implements the ports of `host` and draws the scene's lists: see
[the host contract](../../../docs/contribute/host-contract.md), and `apps/native/src/app/metal.rs` for one end to end.
