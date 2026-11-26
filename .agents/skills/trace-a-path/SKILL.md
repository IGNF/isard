---
name: trace-a-path
description: The acceptance test of isard's architecture — follow one element (a vector tile from its style sheet to the screen, a 3D Tiles tile, a point cloud node, a label) end to end through the code, as a human developer would, and check that every step is where they expect it. Use after porting a slice to the target architecture, before saying a refactor is done, to prepare a workshop walkthrough, and when the user asks to follow a path in the code (« suivre », « traverser », « du process à l'affichage », « où on va »).
---

# Trace a path

The architecture is good when a developer who has never seen the code can follow one element from where it enters
to the pixel, file after file, without searching and without coming back. This is the final exercise of the move to
the target architecture: if a path cannot be traced cleanly, the slice is not finished.

## Produce the walkthrough

One table, one row per step, in the order the element goes through them:

| # | Step (what happens, one sentence) | Family · module | Code (`file:line`, function) |
|---|---|---|---|
| 1 | The style sheet is loaded and its vector source resolved | Systems · fetch port, then Domain · layers::vector_tiles | `…` |

Rules for writing it:
- Start from the public call the application makes (`map.vectorTiles({ style }).vectors()`), end at the draw.
- Every step names a real function at a real line (`grep`, read): nothing from memory.
- Keep it high level: 8 to 12 steps. A step that needs sub-steps to be understood is a sign of a module that mixes.

## The reference shape: every tiled source goes through the same stages

Decided at the workshop of 26/11 for 3D Tiles, and the same for vector tiles, point clouds, terrain and rasters: a
walkthrough of any of them has these stages, in this order, each in the same place. A sibling that skips one, adds
one or puts one elsewhere fails the "same shape" check.

| Stage | Where (target) | 3D Tiles | Vector tiles |
|---|---|---|---|
| 1. The source is described | Domain · `isard-layers::<type>`, its source adapter (root, children, content) behind the engine's `Source` trait | `layers::city` reads `tileset.json` (and the tilesets it points to) | `layers::vector_tiles` reads the style sheet and its TileJSON |
| 2. The nodes are put in the tree | Engine · `graphic-engine::spatial` (one `SpatialTree` per layer) | the tileset's tiles, their bounds and geometric error | the quadtree of the source's levels |
| 3. The tree is traversed for the view | Engine · `graphic-engine::streaming` (one SSE traversal for quadtrees and octrees, budgets, LRU) | refine Replace / Add | the tiles in view, coarser far away |
| 4. The content is fetched | Systems · the `Fetch` port | b3dm, i3dm, pnts, glb | the MVT tile |
| 5. The content is decoded, off the main thread | the `Tasks` port; generic 3D formats in `graphic-engine::formats` (glTF, meshopt, Draco, KTX2), data formats in their layer module | glb through `formats` | MVT, cut and tessellated, in `layers::vector_tiles` |
| 6. The features are styled | Engine · `isard-data::style` (rules, Binding), set by the domain module | colour per feature (3D Tiles features) | the MapLibre style translated into rules |
| 7. Uploaded and drawn | Engine · `graphic-engine::scene` (what to draw) then `renderer` (uploads under a frame budget, frame graph, generic passes) | meshes | fills, lines, extrusions |

The engine only knows the `Source` trait: no `tileset.json`, no COPC page, no MVT in it (stage 1 stays in the
domain).

## Judge it

| Check | Fails when |
|---|---|
| **In order** | the path goes back to a module or a layer it already left (page → worker → page → worker for the same tile) |
| **One step, one module** | a step spreads over several files of different families, or one file does several steps |
| **The family is visible** | the module's header does not say Domain, Engine or Systems and what it does not know (`place-the-code`) |
| **Nothing hidden** | a step happens through a callback set from outside, an optional field, an event nobody declared (`class-review`) |
| **One language per notion** | the same step exists in TypeScript and in Rust (MVT decoding, the choice of tiles) |
| **Names say it** | a module or function name does not tell what the step does (`naming`) |
| **The same shape as its siblings** | two kinds of tiles (vector, 3D Tiles, point cloud) go through different steps for the same thing (choosing the tiles, loading, uploading) |

Each failure goes into the report with the row, the check and the fix. A slice is done when its walkthrough passes
every check.

## Report

The walkthrough table first, then the failures (row → check → fix), then the verdict in one sentence. Keep the
walkthrough with the slice (its PR description, or the architecture docs for a reference path): it is the map the
next developer reads.

## Red flags

- Writing the walkthrough needs "and then, elsewhere…" more than once.
- A step only makes sense after reading a comment that explains a contract.
- The walkthrough of a sibling (3D Tiles beside vector tiles) has a different number of steps for the same stages.
