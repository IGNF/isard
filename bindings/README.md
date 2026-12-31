# The WebAssembly modules' bindings

The entry points through which the SDK loads the crates of [`crates/`](../crates/README.md) in the browser. Each crate
here builds one WebAssembly file, loaded on its own. They are listed once, in
[`scripts/build/modules.ts`](../scripts/build/modules.ts): each module's crate, who loads it, when, its size. The same
list as a table: `docs/architecture.md`, "The engines". What a module exports: the head of its crate's sources.

`military-symbols/` alone is not built nor shipped, the SDK's symbols asking milsymbol: `NOT_SHIPPED` in that list.

## Adding a module

1. Its crate: `bindings/report/` copied, its `Cargo.toml` (`name = "isard-bindings-<folder>"`, `description`,
   `[dependencies]`) and its `src/lib.rs`. Cargo finds it by itself (`bindings/*`).
2. Its row in `scripts/build/modules.ts`: one copied, `kilobytes: 0` until the first build prints its size.
3. `bun scripts/lint/wasm-modules.ts --write`: its URL in `packages/typescript/src/engine-loader.ts` and its line of
   `docs/architecture.md` written from the row. The npm package, the Vite plugin and the size check need nothing.
4. The TypeScript that loads it, with the first use:
   - on the page: `loadedOnce` given `assetUrl('isard_<name>_bg.wasm', undefined, options.assetsUrl)`, as
     `packages/typescript/src/map/report.ts`;
   - in a worker: its key in `TaskModules` (`packages/typescript/src/decoding/tasks.ts`), its URL in `startTaskPool`
     (`engine-loader.ts`), which does not compile until it is there, then `moduleReady` in the trade's `worker/` folder;
   - embedded: `embeddedModule`, as `packages/typescript/src/map/module.ts`.
5. `bun run build`: it stops at the first line if the crate has no row or step 3 was not run, and at the end if the
   module is over its budget, with the size to write in the row (then step 3 again).
6. `bun scripts/test/public-surface.ts`: a file fetched is a new subpath of the package, recorded in
   `tests/fixtures/public-surface.json`.

## What goes here

- The JavaScript boundary of a crate of `crates/`: the `#[wasm_bindgen]` functions and types, their names as the SDK
  calls them (`js_name`), the conversion of their arguments and results (an array of points converted in place, a
  result left in the module's memory).
- One crate per WebAssembly file. Two files loaded at different times (one with the first point cloud, another with the
  first 3D tile) are two crates, so that a page pays only for what it uses.
- An export without a caller in the TypeScript in git may not be dead: the code generated from the `#[api(…)]`
  declarations of `crates/` calls it. Look for its name in the `api.rs` files before removing it.
- Its features, when a crate of `crates/` has one that only matters to this module (the geodesy module turns on
  `isard-geodesy`'s `libm-sincos`).

## What does not go here

- A computation. A projection, a decoder, a traversal is written in its crate of `crates/` and tested there, natively;
  the binding only calls it. A function that does more than convert its arguments, call the crate and convert the
  result is in the wrong place. One exception: `services/` makes a WMTS layer's grid and says which request of an OGC
  tileset follows, since these join `isard-services`, which reads the documents, and `isard-layers`, which holds the
  grids, two crates that do not know each other.
- `wasm-bindgen` in a crate of `crates/`: they stay pure libraries, without a `cdylib` crate type. The exceptions are
  two optional features a binding turns on: `isard-system`'s `web`, the browser's side of the ports, and `isard-rhi`'s
  `wgpu`, WebGPU in the browser.

The rules for a crate's folder are those of every crate: Cargo's layout (`scripts/lint/crate-layout.ts`) and the unit
tests inline (`scripts/lint/inline-tests.ts`).
