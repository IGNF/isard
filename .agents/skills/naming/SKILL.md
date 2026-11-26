---
name: naming
description: isard's naming rules for a type, a class, a function, a module, a field, a constant, a file, in Rust and in TypeScript — English, the same words in both languages, one name for a single type, the content rather than a vague role, set/get pairs, MapLibre's names. Use when creating or renaming any identifier or file (« nommer », « renommer »), and when a name (utils, context, state, Renderer, Grid) does not say what it holds.
---

# Naming

## The rules

1. **In English**: the skills, the agents and the code are in English. Notes may be in French, with technical terms
   kept in English (draw call, worker, upload).
2. **The same words in Rust and TS**: `vector_tiles_in_view` and `vectorTilesInView`, `set_vector_tile_mesh` and
   `setVectorTileMesh`. The trades' names are the same everywhere (`docs/contribute/domain.md`, rule 3):
   `cartography`, `relief`, `city`, `lidar`, `weather`…
3. **One name for a single type** in the whole repository. Today `Grid` designates 7, `Memory` 3, `Node` 3, `Frame` 2:
   before creating a type, `grep` its name; if it exists, take a more precise one (`GeoidGrid`, `TileGrid`).
4. **The name says the content, not a vague role.** To avoid: `utils`, `common`, `core`, `helpers`, `manager`,
   `context`, `state`, `data` alone. The worker's `Renderer` (`decoding/basemap/tiles.ts`) is a style key with its
   layers, not a renderer: a misleading name costs more than a long name.
5. **The unit in the name** of a numeric constant or field when the type does not carry it: `UPLOAD_MS`,
   `cachedMegabytes`, `heightMetres`.
6. **Pairs**: `setX` and `getX` (or a property `x`), `add` and `remove`, `on` that returns `off`. A boolean reads as a
   question: `isDraped`, `hasRelief`, `visible`.
7. **MapLibre's names** when imitating MapLibre: `setPaintProperty`, `source-layer`, `fill-extrusion`. A MapLibre user
   must find them again.
8. **A file is named after its main notion**, singular or plural like the notion: `vectors.ts` for the vectors layer,
   `workerpool.ts` for the pool.

## Renaming

Rename everywhere at once (Rust, TS, docs, examples, skills), in the same PR, without a compatibility alias (no
deprecated shim). For a Rust symbol, the IDE's rename (`rename_refactoring`); then `grep` the old name until there are
zero results.

## Common mistakes

- A generic name (`update`, `refresh`, `recut`) for three close actions on the same object: nobody knows which one to
  call.
- An acronym written two ways (`Mvt` and `MVT`, `Url` and `URL`): follow the rest of the file.
