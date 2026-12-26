---
name: port-to-the-target
description: The procedure for taking code from isard's old codebase into the target architecture (the big cleanup before the iTowns team takes over the project) — notion by notion, never file by file, with a placement table validated before the code, a contract test before replacing an implementation, and the measurement against the old one. Use before porting, rewriting, moving or deleting an existing module, class or file into the new codebase, and when someone proposes to take X as is (« reprendre X tel quel »).
---

# Porting to the target

## The frame (decided on 26/11/2026)

- The target crates are in `crates/`; the old ones were in `legacy/crates/`, deleted on 26 December 2026: what is left to port is in the TypeScript package and in `bindings/engine`. `isard-geodesy` stays
  in `crates/`.
- **The new never imports the legacy** (lint). The legacy may call the new: a ported notion immediately replaces its
  old version, and the product keeps working. The entry points (`apps/`, `packages/`) use both during the
  transition.
- The frame and the target's crates are in `docs/contribute/target.md`; where a fix or a new feature goes in the
  meantime is its transition rule.

The risk of a port is copying the old codebase's mixes into the new one. So a file is not ported: **notions** are
ported, each in its place.

## The steps, in order

1. **List the notions of the source file.** One line each, with `file:line`. A file like
   `cartography/vectortiles.ts` holds eight or more (style loading, worker pool, tile selection, sprites, raster
   layer, factory of other trades…).
2. **Search for each notion elsewhere** (`search-before-writing`): many already exist in two or three versions (tile
   selection in three, MVT decoding in two). The port is the moment to keep only one.
3. **Place each notion** (`place-the-code`) and decide its fate:

   | Notion | Source (`file:line`) | Other versions | Target place | Fate |
   |---|---|---|---|---|
   | Tiles around the view | `cartography/vectortiles/tiles.ts` (deleted) | the native app's `tiles_around` (deleted) | `graphic-engine::streaming` | rewritten, both dropped |

   The fate is **taken over** (moved without change), **rewritten** (same behaviour, other shape) or **dropped**.
   "Taken over" requires the notion to pass the `class-review` grid as it is.
4. **Review the table** with `architecture-review`, then **stop and hand in the table**: the deliverable of a first
   pass is the table and the open decisions, nothing else (no code, no draft in a scratchpad, no "code for after the
   validation"). This holds when the request says "deliver the port" (« livre le port »). This is the checkpoint: a
   table is reviewed in minutes, a diff in hours.
5. **Before replacing one implementation with another**, a contract test that passes on the old one
   (`write-a-contract-test`). It must then pass on the new one. When there is no external reference, a
   **characterization test**: record what the old version does on real cases (a tile of Paris, one of the
   mountains, an empty one), then the new one must give the same thing. An intended difference is stated and
   justified, it does not slip through. When the old version is in TypeScript and the new one in Rust, the cases go
   in one shared fixture file (as `tests/fixtures/crs.json`), read by a TypeScript test, run first on the old
   version, and by the Rust test: a test rewritten from scratch in the new language does not prove the same
   behaviour. A characterization fixture recorded for the port stays in `tests/fixtures/` until its test leaves
   legacy, then moves with it into the target crate's `data/` (as `vector-draws.json`, `mesh-uploads.json`).
5 bis. **One vertical slice at a time**: one notion ported end to end (data, computation, boundary, drawing),
   measured and the old one deleted, before moving to the next. Not ten half-ported notions at the same time.
6. **Write the code** with the gesture skills (`add-a-setter`, `add-a-wasm-export`…), the class reviewed with
   `class-review`.
7. **Measure against the old one** (`perf-measure`): nothing slower.
8. **Delete the old version** in the same change. Two versions that coexist "while migrating" end up diverging.

## Warning signs

- "We take this file as is": a file is not a notion.
- A notion ported without having searched for its other versions.
- Code written before the table is validated.
- The old version left in place after the port.
- A crate or module name chosen by the agent while it is an open question (`place-the-code`: an agent never creates
  a crate).
