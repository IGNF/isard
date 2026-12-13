---
name: wasm-boundary
description: "How a value crosses isard's Rust ↔ JavaScript boundary (wasm-bindgen) — flat typed arrays, wasm_bindgen class with free(), small typed js::object, Result as an exception — and where the exports live. Which shape to choose, not the steps (those: add-a-wasm-export). Use when designing what a method returns to TypeScript (a picked feature, stats, a tile), when reviewing a map.engine.* call, and when the user asks how Rust returns a JS object (« objet JS »)."
---

# The wasm boundary

## Choose the shape from what crosses

| What crosses | Shape | Example in main |
|---|---|---|
| many numbers (points, styles, tiles, ids) | `&[T]` in, `Vec<T>` out: typed arrays, **flat** (`[z, x, y, z, x, y…]`) | `wantedTiles` (`legacy/crates/renderers/wgpu/src/engine.rs`) |
| several arrays computed together | a `#[wasm_bindgen]` struct whose arrays stay in the module's memory, one method saying where (`layout`: a pointer and a length each), JavaScript copying them out at once; on the JS side, **`free()` required**, otherwise the wasm memory leaks | `PreparedVectorTile` (`bindings/vector-tiles/src/vector_tiles.rs`), copied out into one buffer and freed in `decoding/basemap/geometry.ts` |
| a small, rare result (a picked feature, stats) | `crate::js::object(&[…])` with `unchecked_return_type = "…"`, and its TypeScript type declared next to it | `networkStats` (`legacy/crates/renderers/wgpu/src/render/layers/network/bindings.rs:120`) |
| a failure | `Result<T, host::Error>`, which becomes a JS exception | `vectorTileArrived` (`…/vectors/bindings.rs:84`) |

## Rules

- **No automatic serialization** (`serde-wasm-bindgen`, one JS object per element) on a data path: it is slow on
  thousands of features, and it grows the wasm. Measure before introducing one elsewhere (`perf-measure`).
- **No call per element**: one wasm call per tile or per batch, never per feature or per point.
- **No reading back from the engine for a parameter** (`readable-parameters`).
- **An `unchecked_return_type` is not checked**: if the object's shape changes, TypeScript does not see it. Keep it
  for the rare case, and test it.
- **The exports live in a binding crate**: in the target, `isard-bindings`, one crate per module in `bindings/`
  (`bindings/geodesy` for the geodesy module); in the former base, `isard-wgpu` for the engine. A crate of `crates/`
  (geodesy and the rest) never imports `wasm_bindgen`, `js_sys` or `web_sys`. The former base's `module` features
  (`isard-lidar`'s, `isard-weather`'s) keep their pattern until their notion is ported.
- **The public API is declared in Rust** (the `api` module of its trade (`crates/domain/layers/src/feature_layers/api.rs`), wasm-facade). Do not write by hand in the SDK a
  signature that already exists in Rust.
- **Too many positional arguments** (more than 6) is the sign of a missing struct: group the arrays of the same
  notion (a tile, a layer) into a `#[wasm_bindgen]` struct or into a single buffer described by a layout.

## Warning signs

- An `#[expect(clippy::too_many_arguments)]` on a new export.
- A `PreparedVectorTile` (or another wasm class) never `free()`d.
- `JsValue` returned without `unchecked_return_type`.
- A `map.engine.x()` called in a loop over the features.
