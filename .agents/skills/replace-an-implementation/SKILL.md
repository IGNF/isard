---
name: replace-an-implementation
description: The procedure for replacing, rewriting or moving an existing part of isard (a module, a class, a TypeScript file whose rule goes to Rust) — notion by notion, never file by file, with a placement table validated before the code, a contract test before replacing an implementation, and the measurement against the old one. Use before rewriting, moving or deleting an existing module, class or file, and when someone proposes to take X as is (« reprendre X tel quel »).
---

# Replacing an implementation

The risk of a rewrite is copying the mixes of the old file into the new one. So a file is not moved: its **notions** are,
each to its place. The new version replaces the old one in the same pull request, and the product keeps working.

## The steps, in order

1. **List the notions of the source file.** One line each, with `file:line`. A file like
   `cartography/vectortiles.ts` holds eight or more (style loading, worker pool, tile selection, sprites, raster
   layer, factory of other trades…).
2. **Search for each notion elsewhere** (`search-before-writing`): many already exist in two or three versions (tile
   selection in three, MVT decoding in two). This is the moment to keep only one.
3. **Place each notion** (`place-the-code`) and decide its fate:

   | Notion | Source (`file:line`) | Other versions | Its place | Fate |
   |---|---|---|---|---|
   | Tiles around the view | `cartography/vectortiles/tiles.ts` (deleted) | the native app's `tiles_around` (deleted) | `graphic-engine::streaming` | rewritten, both dropped |

   The fate is **taken over** (moved without change), **rewritten** (same behaviour, other shape) or **dropped**.
   "Taken over" requires the notion to pass the `class-review` grid as it is.
4. **Review the table** with `architecture-review`, then **stop and hand in the table**: the deliverable of a first
   pass is the table and the open decisions, nothing else (no code, no draft in a scratchpad, no "code for after the
   validation"). This holds when the request says "deliver it". This is the checkpoint: a
   table is reviewed in minutes, a diff in hours.
5. **Before replacing one implementation with another**, a contract test that passes on the old one
   (`write-a-contract-test`). It must then pass on the new one. When there is no external reference, a
   **characterization test**: record what the old version does on real cases (a tile of Paris, one of the
   mountains, an empty one), then the new one must give the same thing. An intended difference is stated and
   justified, it does not slip through. When the old version is in TypeScript and the new one in Rust, the cases go
   in one shared fixture file (as `tests/fixtures/crs.json`), read by a TypeScript test, run first on the old
   version, and by the Rust test: a test rewritten from scratch in the new language does not prove the same
   behaviour. A fixture both languages read stays in `tests/fixtures/`; one only a crate
   reads is in that crate's `data/`.
5 bis. **One vertical slice at a time**: one notion replaced end to end (data, computation, boundary, drawing),
   measured and the old one deleted, before moving to the next. Not ten half-done notions at the same time.
6. **Write the code** with the gesture skills (`add-a-setter`, `add-a-wasm-export`…), the class reviewed with
   `class-review`.
7. **Measure against the old one** (`perf-measure`): nothing slower.
8. **Delete the old version** in the same change. Two versions that coexist "for a while" end up diverging.

## Warning signs

- "We take this file as is": a file is not a notion.
- A notion moved without having searched for its other versions.
- Code written before the table is validated.
- The old version left in place.
- A crate or module name chosen by the agent while it is an open question (`place-the-code`: an agent never creates
  a crate).
