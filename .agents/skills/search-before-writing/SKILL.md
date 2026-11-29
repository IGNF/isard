---
name: search-before-writing
description: What to search for in isard before writing a function, a type, a constant or a module — the existing implementation in Rust and in TypeScript, under other names, the written rule, the decision already made — so as not to create a second version. Use before writing any new function, type, constant or utility, and when about to write a computation that "must exist somewhere" (« doit bien exister quelque part ») (tiles in view, Mercator conversion, decoding, style evaluation, clip).
---

# Search before writing

Code generated without looking at what exists duplicates. In isard, the same notion often already exists in two or
three versions. Tile selection has three: `select_lifted` (`legacy/crates/core/src/view/tiles.rs`, reached from the
page through `vectorTilesInView`), `tilesAround` (`packages/typescript/src/cartography/vectortiles/tiles.ts`) and
`tiles_around` (`legacy/crates/core/src/cartography/vector_tiles.rs`, used by the native app). MVT decoding had two (a
TypeScript reader and a Rust one, until `isard-layers::vector_tiles::mvt` replaced both), and `OVERZOOM_LEVEL` is in
two files.
Each new copy makes the problem worse.

## Where to search, in this order

1. **The code, in both languages, by the notion and not only by the name**:
   ```sh
   grep -rniE "tiles.?around|in.?view|select" crates legacy/crates packages/typescript/src apps --include='*.rs' --include='*.ts'
   ```
   Also search for the domain words (Mercator, overzoom, clip, extent) and the constants (the value `18`, `4096`).
2. **The pure crates first** (`legacy/crates/core`, `crates/domain/geodesy`): what is there does not have to be rewritten in TS.
   Call it through its wasm module.
3. **The docs and the rules**: `docs/contribute/domain.md` (section "By subject"), `docs/architecture.md`.
4. **The decisions**: `docs/contribute/target.md` (the target's crates, the shared notions, what is decided and what
   is proposed), the issues cited in `docs/architecture.md` ("Directions").

## Report

List every version found in a table (name, `file:line`, language, callers) before deciding. A grep hit left out of
the table is a version lost.

## What to do with it

| Found | Do |
|---|---|
| exactly what is needed | call it |
| almost (one more parameter) | extend that one, and its callers stay green |
| two versions that already exist | keep one, migrate the callers, delete the other (or, if it is not the subject, report it with the table above and a proposal: which one stays, what it costs to measure) |
| nothing | write it, in the place given by `place-the-code`, and say in the report what was searched |

## Warning signs

- A new function whose name is close to an existing one (`tilesNear` next to `tilesAround`).
- A geometry or projection computation written in TS while a pure crate does it.
- A constant whose value already appears elsewhere.
