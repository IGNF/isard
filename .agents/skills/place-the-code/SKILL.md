---
name: place-the-code
description: Where a notion, a module or a file goes in isard's crates — systems, technique or domain, then which crate and which module, split in two when the notion has a "how" and a "what", each half in a single place. Use when the user asks where to put code (« où mettre »), before adding or moving a module, when drawing or changing the crate split, or when a notion (text, time, relief, sun, formats, geocoding) seems to belong in two places.
---

# Placing the code

The structure **in force** is in `docs/contribute/domain.md` and `scripts/lint/trades.json` (it is authoritative for
the current code). The **target** structure, proposed at the 26/11/2026 workshop and still to be confirmed, is
summarized below. The criteria below apply to both.

## The questions, in order

Answer each one before moving to the next; the first one that decides gives the level.

1. **Does it touch the outside?** Network, files, real clock, threads, GPU, browser → **systems**: a port (trait,
   without implementation) and its implementations (web, native; a backend of the RHI). Nothing else calls `js_sys`,
   `web_sys`, `std::net`, `std::fs` or a graphics API.
2. **Does it say *how* to draw or compute, without knowing what a map is?** (no lon/lat, date, MapLibre style, data
   format) → **technique**. Otherwise → **domain**.
3. **In the domain, what kind?**

   | The notion is… | Target crate |
   |---|---|
   | reference frames, projections, geoid | `isard-geodesy` |
   | the base of every map: layers and their order, geo camera, navigation, the map's dates and clock | `isard-map` |
   | a **data type displayed** continuously (tiles, point cloud, field, relief, labels, backdrop): its format, its adapter, its style | `isard-layers`, one module per type |
   | a **computation** on the scene (visibility, cut, simulation) | `isard-analysis` |
   | a **question asked to a server** and its answer (geocoding, routing, heights at points, catalog) | `isard-services`, one trait per service |
   | the logic of a widget (compass, scale, attribution), without DOM | `isard-widgets` (or `isard-map`, open question) |

4. **Split.** A notion that has a "how" and a "what" is split in two: the technique draws, the domain decides and
   sets. Each half exists in **one single** place (next table).
5. **Dependencies downward.** Domain → technique → systems; the technique receives **values** (a light direction, a
   delta, typed arrays), it never imports the domain. Within the domain: map imports neither layers, nor services,
   nor widgets; an `isard-layers` module imports a neighbour only through an edge of `trades.json`.
6. **No obvious place?** It is an architecture decision: put it (skill `architecture-decision`), do not create a
   crate or a "utils" module yourself.

## The shared notions (26/11 target)

| Notion | Domain (what, rules) | Technique (how) |
|---|---|---|
| Text | `layers::labels`: what to label, text of the attributes, rules along lines, priorities, PBF glyphs and sprites | `scene` + `renderer`: SDF text (halo included), shaping, atlas, on-screen collisions |
| Relief | `layers::relief`: elevation tiles, geoid applied | `renderer`: draping pass |
| Backdrop | `layers::backdrop`: the body (Earth, Moon, Mars), its atmosphere | `renderer`: atmosphere and sky passes |
| Fields | `layers::fields`: the field and its meaning; `data::grids`: the values, spatial interpolation | `scene`: particles |
| Time | `map::time`: ISO and CF dates, the map's clock, series of steps, sun position | `graphic-engine::time`: frame time, delta, animations; no date |
| Budgets | — | `streaming` (loading, memory), `renderer` (uploads per frame) |
| Formats | in the module of the data type (MVT, COPC, tileset.json, GRIB2…) | `formats`: glTF, meshopt, Draco, KTX2, Basis only |
| Service / source | `isard-services`: a request, a response | —; what is displayed continuously is a source, in `isard-layers` |
| Collisions | `map`: the eye kept above the ground | `renderer`: on-screen labels |

Target in short: domain `isard-geodesy`, `isard-map`, `isard-layers`, `isard-analysis`, `isard-services`,
`isard-widgets`; technique `isard-graphic-engine` (spatial, streaming, scene, renderer, shaders, formats, time),
`isard-data` (features, grids, style); systems `isard-system` (ports, web, native), `isard-rhi` (interface, wgpu,
metal, vulkan). Entry points outside the levels: isard-bindings, SDK, apps/native, tools.

The `isard-layers` modules, one per data type: `vector_tiles` (MVT, MapLibre style), `city` (extrusions, models,
3D Tiles), `lidar` (LAS, LAZ, COPC, EPT, Potree), `fields` (GRIB2, NetCDF), `imagery` (panoramas, projectors),
`backdrop`, `labels`, `relief`, `feature_layers`, `xyz` (rasters and terrain in tiles, COG included); `networks` and
`defense` (symbology) proposed, open question. A type that is not there is a new module: propose it, do not file it
in a neighbour. What is not displayed on the map (a frames-per-second counter, a debugging tool) is not a widget: its
value comes from the engine, its display from the entry points.

## Example

"The animation of a GRIB2's clouds, one step per hour": reading the GRIB2 and the field's meaning →
`layers::fields`; values of each step → `data::grids`; series of steps, clock, factor between two steps →
`map::time`; delta that moves the clock forward → `graphic-engine::time`; the drawing → `scene` / `renderer`. Five
places, no notion twice.

## Making the place visible to a human

A developer who opens a file must know in one line whether it is in the domain or in the technique, without knowing
the rest. Each module therefore starts with a doc header whose first sentence says its family and its notion:

```rust
//! Domain · vector_tiles — the MapLibre style read and evaluated into per-feature rules; does not know how things are drawn.
```
```ts
/** Engine · renderer — the tiles' upload queue under a per-frame budget; does not know what a map is. */
```

The second half of the sentence says **what the module does not know**: it is what prevents mixing. A module whose
header does not fit in one sentence of this kind mixes two notions (`class-review`, check 1).

The names of the crates and folders carry the same family as the header, and the lint checks that the technique
never imports the domain (`scripts/lint/dependency-rule.ts`, to be extended to the target's families).

## Common mistakes

- Putting the same notion on both sides ("collisions and SDF text" in the engine *and* in the labels).
- A data format in the engine because it "gets decoded" (COPC, tileset.json): it goes in its data type.
- A service filed with the sources (the Géoplateforme's geocoding is a service; its WMTS tiles are a source).
- A module that mixes data and processing (the tree and its traversal; the field and its particles).
- The technique importing the domain "just for one value" (the sun position): pass the value.
- A name that does not say its content (`utils`, `core`, `common`): it is the sign of a mix.
