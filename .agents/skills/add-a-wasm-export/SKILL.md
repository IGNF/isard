---
name: add-a-wasm-export
description: The steps to add or change an engine call exposed to JavaScript (a js_name method of Engine, wasm-bindgen) in isard — where to write it, what the export method contains, the doc, the build, the checks, the generated files to redo. Use when the TypeScript needs a new map.engine.* call (« ajouter un export wasm »), when changing an export's signature, and when declaring an engine = "…" call in legacy/crates/engine/src/public.
---

# Add a wasm export

The shape of the values (typed arrays, class, object, error) is in `wasm-boundary`. Here, the steps.

## The steps

The paths below are those of `main`. In the target (workshop of 26/11), the logic goes in the module of its trade or of
its engine (`isard-map`, `isard-layers::<module>`, `isard-graphic-engine::<module>`), and the exports in
`isard-bindings`: one crate per separately loaded module in `bindings/` (`bindings/geodesy` today), never a `module`
feature of a crate of `crates/` (`bindings/README.md`). The former base keeps its pattern (the `module` feature of
`legacy/crates/*`, the engine's exports in `isard-wgpu`) until its notion is ported. The rest of the steps does not
change.

1. **The logic first, outside the export**: in `isard-engine` (`legacy/crates/engine/src/api.rs`, a method of `Map`), and the
   computation in `isard-core` or `isard-scene`. It is tested in Rust without a browser.
2. **The export, thin**, in the trade's `bindings.rs` under `legacy/crates/renderers/wgpu/src/` (for example
   `render/layers/vectors/bindings.rs`), in a `#[wasm_bindgen] impl Engine` block:
   ```rust
   /// The vector tiles from `min_z` to `max_z` the view wants … (the doc says what, units, order)
   #[wasm_bindgen(js_name = vectorTilesInView)]
   pub fn vector_tiles_in_view(&self, min_z: u8, max_z: u8, reach: f64, previous: &[u32]) -> Vec<u32> {
       self.map.vector_tiles_in_view((min_z, max_z), reach, previous)
   }
   ```
   The body delegates: a few lines, no computation. The `js_name` is the Rust name in camelCase, the same words.
3. **The doc**: every export documented (the lint enforces it), with `# Errors` if it returns a `Result`.
4. **Build**: `bun run build` rebuilds the wasm and its declaration `packages/typescript/src/wasm/isard_webgpu.d.ts`.
5. **If it carries the public API**: declare it in `legacy/crates/engine/src/public/` with `engine = "<jsName>"`, then
   `bun run api`. `wasm-facade check`, in the lint, rejects a declared call that is not exported or is exported twice.
6. **Call it from the TS side** from the class that needs it, once per tile or per batch, never per feature.
8. **React Native**: if the public API changes, rebuild `packages/react-native`, then a full `bun run test` before
   pushing.

## Common mistakes

- The computation written in the export: it is no longer testable without wasm, and native does not have it.
- A new export with 18 positional arguments (`#[expect(clippy::too_many_arguments)]`): group by notion
  (`wasm-boundary`).
- An export that only serves the TS while native (`apps/native/src/app/target.rs`, `MapTarget`) needs it too: the
  `Map` method serves both (the vector tile layers': the `VectorTileMap` trait), the export is only a facade.
