---
name: place-the-code
description: Where a notion, a module or a file goes in isard's crates — systems, technique or domain, then which crate and which module, split in two when the notion has a "how" and a "what", each half in a single place. Use when the user asks where to put code (« où mettre »), before adding or moving a module, when drawing or changing the crate split, or when a notion (text, time, relief, sun, formats, geocoding) seems to belong in two places.
---

# Placing the code

The structure is in `docs/contribute/domain.md` (the rules, the shared notions, what is where) and
`scripts/lint/trades.json` (the trades and their dependencies); why it is so, in `docs/contribute/decisions.md`. Reread
them before placing a notion: when this skill and they differ, they win.

## The questions, in order

Answer each one before moving to the next; the first one that decides gives the level.

1. **Does it touch the outside?** Network, files, real clock, threads, GPU, browser → **systems**: a port (trait,
   without implementation) and its implementations (web, native; a backend of the RHI). Nothing else calls `js_sys`,
   `web_sys`, `std::net`, `std::fs` or a graphics API.
2. **Does it say *how* to draw or compute, without knowing the map's rules?** (no reference system, service, date,
   MapLibre style, data format) → **technique**. Otherwise → **domain**. The technique draws in the Web Mercator square and
   in ECEF; only the grids of values and the flows' particles hold longitudes and latitudes
   (`docs/contribute/decisions.md`, "The criterion").
3. **In the domain, what kind?**

   Networks and defense are layers.

   | The notion is… | Crate |
   |---|---|
   | reference frames, projections, geoid | `isard-geodesy` |
   | the base of every map: layers and their order, geo camera, navigation, the map's dates and clock | `isard-map` |
   | a **data type displayed** continuously (tiles, point cloud, field, relief, labels, backdrop): its format, its adapter, its style | `isard-layers`, one module per type |
   | a **computation** on the scene (visibility, cut, simulation) | `isard-analysis` |
   | a **question asked to a server** and its answer (geocoding, routing, heights at points, catalog) | `isard-services`, one trait per service |
   | the logic of a widget (compass, scale, attribution), without DOM | `isard-widgets` |

4. **Split.** A notion that has a "how" and a "what" is split in two: the technique draws, the domain decides and
   sets. Each half exists in **one single** place (the shared notions, below). A shader is a "how": it goes in the
   graphic engine, a trade's too, with its pass. A domain crate brings WGSL only as a material of its own on its geometry
   (`CustomMaterial`; `docs/contribute/decisions.md`, "Shaders").
5. **Dependencies downward.** Domain → technique → systems; the technique receives **values** (a light direction, a
   delta, typed arrays), it never imports the domain. Within the domain: map imports neither layers, nor services,
   nor widgets; layers imports neither services nor widgets; an `isard-layers` module imports a neighbour only through an
   edge of `trades.json` (`scripts/lint/crate-borders.ts`, `scripts/lint/trades.ts`). A crate's level is
   its folder: `crates/domain/`, `crates/technique/`, `crates/systems/`; `scripts/lint/dependency-rule.ts` fails on a
   dependency upward or a crate outside these folders.
6. **No obvious place?** It is an architecture decision: put it (skill `architecture-decision`), do not create a
   crate or a "utils" module yourself.

## The shared notions

A notion with a "what" and a "how" has one place for each half: rule 8 of
`docs/contribute/domain.md` (text, relief, backdrop, fields, time, budgets, formats, service or source, widgets,
collisions). The crates are in `docs/contribute/decisions.md`. A data type that has no module is a
new module: propose it, do not file it in a neighbour. What is not displayed on the map (a frames-per-second counter,
a debugging tool) is not a widget: its value comes from the engine, its display from the entry points.

## Example

"The animation of a GRIB2's clouds, one step per hour": reading the GRIB2 and the field's meaning →
`layers::fields`; values of each step → `data::grids`; series of steps, clock, factor between two steps →
`map::time`; the real time of the frame → the port `Clock` of `isard-system`, read by the host and passed down as a
value (`now`); the drawing → `scene` / `renderer`. Five
places, no notion twice.

## Making the place visible to a human

A developer who opens a file must know in one line whether it is in the domain or in the technique, without knowing
the rest. Each module therefore starts with a doc header whose first sentence says its family and its notion:

```rust
//! Domain · vector_tiles — the MapLibre style read and evaluated into per-feature rules; does not know how things are drawn.
```
```ts
/** Engine · renderer — the tiles' upload queue under a per-frame budget; does not know what the tiles hold. */
```

The second half of the sentence says **what the module does not know**: it is what prevents mixing. A module whose
header does not fit in one sentence of this kind mixes two notions (`class-review`, check 1).

The names of the crates and folders carry the same family as the header, and the lint checks that the technique
never imports the domain (`scripts/lint/dependency-rule.ts`).

## Common mistakes

- Putting the same notion on both sides ("collisions and SDF text" in the engine *and* in the labels).
- A data format in the engine because it "gets decoded" (COPC, tileset.json): it goes in its data type.
- A service filed with the sources (the Géoplateforme's geocoding is a service; its WMTS tiles are a source).
- A module that mixes data and processing (the tree and its traversal; the field and its particles).
- The technique importing the domain "just for one value" (the sun position): pass the value.
- A name that does not say its content (`utils`, `core`, `common`): it is the sign of a mix.
