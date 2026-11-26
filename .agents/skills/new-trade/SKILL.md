---
name: new-trade
description: The procedure for adding to isard a format, a layer, a source or a whole trade, end to end and in the right place — the trade in scripts/lint/trades.json, the Rust and TypeScript code in the trade's folders, the tests in the right place, the data in data/, the example in five versions, the docs, the CHANGELOG, the measurement against main. Use when the user asks to add a format (LiDAR, raster, weather (« météo »)…), a layer (« couche »), a data source, a geometry type or a new trade (« métier »), or asks where to put (« où mettre ») new code.
---

# Adding a format, a layer or a trade

> **WebGL2 is being removed (decided 26/11/2026): on the web, isard is WebGPU only.** New work targets WebGPU; the WebGL2 steps below stay only until the removal lands, then go.

The rules and their why are in `docs/contribute/domain.md` (it is authoritative: reread it); the trades table
in `scripts/lint/trades.json`. In short: crates follow layers, folders follow trades, with the same
English names in Rust, in the engine, in the SDK's `src/` and `test/`; the base keeps only what every trade
uses; **performance above everything**.

## 0. Target or legacy?

The code is moving to a target architecture (`docs/contribute/target.md`), and the transition rule there decides
where new work goes (proposed, to confirm): a fix goes to the legacy code (or the TypeScript package) where the bug
is; a new feature goes to the target when its crate and module exist in `crates/`, otherwise to the legacy code or
the TypeScript package, by the steps below, with one line in its pull request saying which slice will port it (for
example: "a new raster format: ported with the `isard-layers::xyz` slice"). The target's place for each data type is
in `docs/contribute/target.md` (`isard-layers`, one module per type); the steps below are those of today's code.

## 1. Which trade?

Who uses it, which trade will maintain it? Take the existing trade in `trades.json` that owns it
(`geodesy`, `data`, `cartography`, `relief`, `city`, `lidar`, `imagery`, `weather`, `networks`, `defense`,
`analysis`…). A generic exchange format goes in `data`. A **new** trade is the maintainer's decision:
propose it with what it would contain and its dependencies, do not create it yourself.

New dependencies on other trades: declare them in `uses` (`trades.json`), in the same direction on the Rust
and TS sides, without a cycle. Going through the base to avoid declaring an edge is a workaround.

## 2. A crate or a folder?

A folder of the trade in its layer's crate, by default (`legacy/crates/core/src/<trade>/` for pure computation,
`legacy/crates/renderers/wgpu/src/render/<trade>/` for drawing). A separate crate only if the trade is **loaded
separately** (a wasm module downloaded only when the map uses it, like `lidar`, `weather`, `tiles3d`) or
**owned separately** (like `geodesy`). Decoding a heavy format goes in a worker, never on the main thread.

## 3. The code

- **Rust**: computation and decoding in a pure crate (without wgpu or the browser: `scripts/lint/dependency-rule.ts`); the
  drawing in the engine, through the draw list (`isard_core::draw`, #501), the shaders built in
  `render/shaders.rs`. Unit tests inline at the end of the module (`#[cfg(test)] mod tests { use super::*; … }`), integration in `<crate>/tests/`, the crate's own data and
  fixtures in `<crate>/data/`.
- **TypeScript**: `packages/typescript/src/<trade>/` (the trade's source, decoder, layer, style); the public export
  in `index.ts` or the fitting entry point; the tests in `test/<trade>/`, shared helpers in
  `test/shared/`. The repo's style: const, arrow functions, array methods, type guards rather than `as`.
- **A single implementation** of a computation: no formula copied into TS from a Rust crate (go through its
  wasm module, in batches on typed arrays).

## 4. The example and the docs

- An example in `examples/<name>/` in **five versions** (TypeScript, React, Python, React Native, web component), that
  the visual tests compare; its network fixtures; its thumbnail.
- The layer's or format's page in `docs/`, `api.md`, the sidebar (skill `docs-up-to-date`).
- A public option, setter or getter is declared in Rust and generated (skill `generated-api`): `bun run build` runs
  `bun run api`, which writes the TypeScript facade, React, the web component, Python and React Native's
  `packages/react-native/src/methods.ts` again; never edit those by hand.
- `CHANGELOG.md` `[Unreleased]`, Added.
- The trades table regenerated if `trades.json` changes (`bun scripts/lint/trades.ts --write`).

## 5. Measurement and checks

- Skill `perf-measure` against main (measurement lock): `bun run perf`, `bun run profile <example> --parts`, the
  first image, the memory; the size table read in full (a budget is raised only on purpose, with its
  history line).
- Skill `port-check` if the drawing changes (WebGPU and WebGL2).
- Agents `structure-rust` / `structure-ts` on the branch; agent `geodesy` if the format touches CRSs or
  heights; agent `spatial-data` for the actual display (tiles, LOD, georeferencing).
- Skill `before-merge` before asking the maintainer for the push.
