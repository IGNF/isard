---
name: wasm-boundary
description: "How a value crosses isard's Rust ↔ JavaScript boundary (wasm-bindgen) — flat typed arrays, wasm_bindgen class with free(), small typed js::object, Result as an exception — and where the exports live. Which shape to choose, not the steps (those: add-a-wasm-export). Use when designing what a method returns to TypeScript (a picked feature, stats, a tile), when reviewing a map.engine.* call, and when the user asks how Rust returns a JS object (« objet JS »)."
---

# The wasm boundary

## Choose the shape from what crosses

| What crosses | Shape | Example in main |
|---|---|---|
| many numbers (points, styles, tiles, ids) | `&[T]` in, `Vec<T>` out: typed arrays, **flat** (`[z, x, y, z, x, y…]`) | `vectorTileKeys` (`bindings/engine/src/cartography/vectors/bindings.rs`) |
| several arrays computed together | a `#[wasm_bindgen]` struct whose arrays stay in the module's memory, one method saying where (`layout`: a pointer and a length each), JavaScript copying them out at once; on the JS side, **`free()` required**, otherwise the wasm memory leaks | `PreparedVectorTile` (`bindings/vector-tiles/src/vector_tiles.rs`), copied out into one buffer and freed in `cartography/worker/vectors.ts` |
| a small, rare result (a picked feature, stats) | `crate::js::object(&[…])` with `unchecked_return_type = "…"`, and its TypeScript type declared next to it | `networkStats` (`bindings/engine/src/networks/bindings.rs`) |
| a description the page gives (a layer's style, a volume) | `&JsValue` read as JSON by `js::json_of`, then the struct's `from_json` (serde), the names of its declaration | `setTiles3dStyle` (`bindings/engine/src/city/tiles3d/bindings.rs`) |
| a failure | `Result<T, host::Error>`, which becomes a JS exception | `vectorTileArrived` (`…/vectors/bindings.rs`) |

## Rules

- **A page's value is read by `isard_system::web::values`** (`object`, `number`, `milliseconds`, `list`, `numbers`,
  `floats`), which answers an error naming it. An import that throws on a wrong value (`js_sys::Array::from(&undefined)`)
  leaves the exported method without running a destructor: the engine stays borrowed, and every later call of the page
  fails (« recursive use of an object »). `clippy.toml` refuses those functions. The same goes for a `Vec<String>`
  given something else than texts: the TypeScript makes them texts where the page's value enters.
- **No automatic serialization** (`serde-wasm-bindgen`, one JS object per element) on a data path: it is slow on
  thousands of features, and it grows the wasm. Measure before introducing one elsewhere (`perf-measure`).
- **No call per element**: one wasm call per tile or per batch, never per feature or per point.
- **No reading back from the engine for a parameter** (`readable-parameters`).
- **An `unchecked_return_type` is not checked**: if the object's shape changes, TypeScript does not see it. Keep it
  for the rare case, and test it.
- **The exports live in a binding crate**, one per module in `bindings/` (`bindings/geodesy` for the geodesy module,
  `bindings/engine` for the page's engine, its exports in the module of their trade). A crate of `crates/`
  (geodesy and the rest) never imports `wasm_bindgen`, `js_sys` or `web_sys`. Each module loaded apart is a crate of
  `bindings/`, a row of `scripts/build/modules.ts` (`bindings/README.md`, "Adding a module").
- **The public API is declared in Rust** (the `api` module of its trade (`crates/domain/layers/src/feature_layers/api.rs`), wasm-facade). Do not write by hand in the SDK a
  signature that already exists in Rust.
- **Too many positional arguments** (more than 6) is the sign of a missing struct: group the arrays of the same
  notion (a tile, a layer) into a `#[wasm_bindgen]` struct or into a single buffer described by a layout.

## Warning signs

- An `#[expect(clippy::too_many_arguments)]` on a new export.
- A `PreparedVectorTile` (or another wasm class) never `free()`d.
- `JsValue` returned without `unchecked_return_type`.
- A `map.engine.x()` called in a loop over the features.
