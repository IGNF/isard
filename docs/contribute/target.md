# The target architecture

isard is being rebuilt, in the same repository, into a target architecture the team worked out in November 2026.
This page is where that target is written down: the crates and their modules, where each shared notion goes, the
rules that go with them, and how code moves from the former base to the target. Each point says whether it is
**Decided** or **Proposed (to confirm)**: a proposed point guides new work and reviews, but it can still change, and
the code is not held to it by a check yet.

The code of today follows the rules of [Trades, and where their code lives](./domain) (rules 1 to 7 describe the
former base, `legacy/crates/` and the TypeScript package); this page describes where the code goes next. The
procedure for moving a notion is the skill `port-to-the-target` (`.agents/skills/port-to-the-target/SKILL.md`), and
the questions to decide where a notion goes are the skill `place-the-code`.

## The criterion

Each notion appears once. The **technique** says how to draw or compute, without knowing what a map is (no
longitude, no date, no data format, no MapLibre style). The **domain** says what to show and by which rules. A domain
module does not rewrite what the engine does: it sets its parameters. The **systems** are what touches the outside
world (network, files, clock, threads, GPU, browser), behind ports.

## Decided

| Decision | What it means |
|---|---|
| **Same repository, two places** | The target's crates are in `crates/`. The former base moved to `legacy/crates/` (`core`, `engine`, `scene`, `renderers/*`, `tiles3d`, `lidar`, `weather`, `tools`). `isard-geodesy` stays in `crates/` (`crates/domain/geodesy`), unchanged in the target. |
| **One folder per level** | `crates/domain/`, `crates/technique/`, `crates/systems/`: a crate's level is its folder, chosen when it is created (skill `place-the-code`). A level depends only on its own and on those below it, domain → technique → systems, checked by path in `scripts/lint/dependency-rule.ts`; a crate of `crates/` outside these folders fails the lint (decided 27 November 2026). |
| **The new never imports the legacy** | No crate of `crates/` depends on a crate of `legacy/`, not even for its tests (`scripts/lint/dependency-rule.ts`). The legacy may call the new, so that a ported notion replaces its old version at once. The entry points (`apps/`, `packages/`) may use both during the transition. |
| **Vertical slices** | A notion is ported end to end (data, computation, boundary, drawing), measured against the old version, and its legacy part is deleted in the same pull request. Never a file at a time, never ten notions half ported. |
| **Legacy frozen** | `legacy/` takes fixes only, no new notion. It is deleted once nothing uses it. |
| **One `SpatialTree`** | COPC, EPT, Potree, 3D Tiles, vector tiles, terrain and rasters are all quadtrees or octrees. Each layer instantiates a common `SpatialTree` instead of having a crate and a traversal per format (below). |
| **WebGPU only, WebGL2 removed** | On the web, isard runs on WebGPU only; the WebGL2 fallback is being removed. This replaces an earlier rule ("WebGL2 for display only, no GPU computing there"). The known risk is Firefox on Linux, where WebGPU is still behind `dom.webgpu.enabled` in release builds. |
| **A visualization API only** | Neither the SDK nor the crates open files or take system paths. Natively, the application does its own I/O and gives isard data, or implements isard's ports (as `apps/native` does for the network). Today `std::fs` appears only in tests and in `apps/native`. |
| **proj4 strings read in geodesy** | No PROJ and no EPSG database. `isard-geodesy` reads proj4 definitions (lcc, tmerc, utm, stere) into its precomputed `Conic` and `Transverse` projections; proj4js stays the fallback for other families. Measured on one million Lambert-93 points, natively: proj4js about 280 ms, proj4rs about 197 ms, isard-geodesy about 41 ms. proj-core was set aside: its 1.1 MB EPSG table is always included and it fails without an EPSG code. |
| **The API generated from Rust** | The public API is declared once in Rust and the TypeScript facade, React, the web component, Python, React Native and the reference are generated from it by wasm-facade (`bun run api`, run by `bun run build`). See the skill `generated-api`. |
| **Vocabulary** | Technical terms stay in English (draw call, frame graph, worker, upload). One name means one type: today there are seven `Grid`, three `Memory`, three `Node` and two `Frame`, which the target does not carry over. |

### The `SpatialTree`

One structure for every hierarchical source, laid out as a Structure of Arrays with `u32` indices and no pointers,
so that its columns can go to the GPU as storage buffers unchanged:

```rust
struct SpatialTree<C> {
    bounds:   Vec<[f32; 4]>,   // bounding sphere: center relative to `origin`, radius (an OBB column if needed)
    error:    Vec<f32>,        // geometric error in metres (spacing, geometricError, tile size)
    parent:   Vec<u32>,
    children: Vec<[u32; 2]>,   // (first child, count) in one contiguous array of children
    flags:    Vec<u32>,        // refine Replace or Add, has content, children unknown (a page to load)
    state:    States<C>,       // the loading state, already shared by 3D Tiles and COPC today
    origin:   DVec3,           // f64 anchor (ECEF or Mercator); everything else f32 relative to it
    content:  Vec<Option<C>>,  // the node's GPU content (handles)
}
```

- The path of a node: fetch, parse in a worker, insert the nodes, fetch the content, decode it in a worker, write
  buffers in the GPU's layout, upload, store the handles in `content[node]`.
- Each format has a **source adapter**, a module and not a crate: its root, its children (computed, read from a
  `tileset.json`, from a COPC page) and how its content loads. The heavy decoders (LAZ, Draco, KTX2) stay
  WebAssembly modules loaded apart.
- One generic traversal, monomorphized (no `dyn` call per node), modelled on cesium-native's `Tileset::updateView`
  and on 3DTilesRendererJS. It replaces the three traversals of today (`legacy/crates/core/src/view/tiles.rs`,
  `legacy/crates/tiles3d/src/tileset/traversal.rs`, `legacy/crates/lidar/src/traversal.rs`) and is measured against
  them.
- Selection on the GPU (frustum and screen-space error in a compute pass over the columns, a visible list and
  indirect draws, load requests read back one or two frames late) is to be evaluated: it does not exist today, and it
  is adopted only if it measures faster than the CPU traversal at isard's sizes (a few thousand nodes loaded).

## Proposed (to confirm): ten crates

The workshop of 26 November 2026 proposed to go from about twenty crates to ten, each cut into modules. This split is
**Proposed (to confirm)**.

| Level | Crate | Modules |
|---|---|---|
| Domain | `isard-geodesy` | unchanged; a crate of its own because another team maintains it and it is used without the map |
| Domain | `isard-map` | `map`: the layers, their order, the selection; defines the traits `Layer` and `Ground` that the domain modules implement. `camera` and `navigation`: the geographic camera, its moves, the eye kept above the ground. `time`: ISO and CF dates, the map's clock (play, speed, range), the features' dates, series of steps, the sun's position; it moves forward by the engine's delta |
| Domain | `isard-layers` (name to settle; or `isard-sources`) | `vector_tiles`: MVT, the cut, the MapLibre style turned into rules. `city`: extrusions, models, 3D Tiles (tileset.json, b3dm, i3dm, pnts, the adapter). `lidar`: LAS, LAZ, COPC, EPT, Potree, their adapters, the points' style. `fields`: a field and its meaning, vectors, ramps, GRIB2, NetCDF (not only weather). `imagery`: panoramas, projectors. `backdrop`: the body and its atmosphere. `labels`: what to label, the attributes' text, the rules along lines (the merge of line pieces included), priorities, PBF glyphs and MapLibre sprites. `relief`: elevation tiles, the geoid applied. `feature_layers`: the features of `isard-data` placed on the map (anchor, altitude). `xyz`: the adapter and the tile matrix sets of rasters and terrain |
| Domain | `isard-widgets` (new) | the logic of the widgets, without DOM: compass (bearing, pitch, back to north), scale (a length at a latitude and in the CRS), coordinates (the position under the cursor, through geodesy), attribution (through the `Layer` trait), time slider (its range and steps from `map::time`), minimap, overlays (markers and popups placed after each frame), search (shows the suggestions of any `Geocoder`). The drawing stays in the SDK (DOM) and in `apps/native`; the gestures stay there too and drive `map::camera`. Imports `map`, `services` and `geodesy`; neither `map` nor `layers` imports it |
| Domain | `isard-services` (new) | remote services, one question and one answer each: `geocoding` (`Geocoder`, `ReverseGeocoder`), `routing` (`Router`: routes, isochrones), `elevation` (heights at points without loading tiles), `catalog` (GetCapabilities, OGC API collections); `geoplateforme`, the default implementations. Asynchronous traits over the `Fetch` port; an application can plug its own. The sources of what the map displays (WMTS, WMS, 3D Tiles, LiDAR HD tiles, the Géoplateforme's included) stay in `isard-layers`. Imports `geodesy` and the ports; neither `map` nor `layers` imports it |
| Domain | `isard-analysis` | `visibility` (viewsheds, lines of sight, clipping); `networks`; `defense` (on `layers::labels`, an edge in `trades.json`); street wind (from weather) |
| Technique | `isard-graphic-engine` | `spatial`: the `SpatialTree` alone. `streaming`: the traversal by screen-space error, state transitions, budgets, LRU, the `Source` trait without implementation. `scene`: what to draw, without a GPU (lines, fills, circles, SDF text, particles). `renderer`: render preparation, uploads, the frame graph, generic passes (EDL, draping, atmosphere, sky), on-screen collisions, picking; GPU culling to evaluate. `shaders`: generic WGSL. `formats`: generic 3D formats only (glTF, meshopt, Draco, KTX2, Basis). `time`: the frame's time read through the `Clock` port, the delta, the animations' clock; no date |
| Technique | `isard-data` | `features`: lines, polygons, points and their attributes in isard's own columns, stable ids; GeoArrow accepted as input, read from the buffers of the table the application brings, without depending on Arrow or arrow-rs. `grids`: values on a grid, spatial interpolation (time steps are in `map::time`). `style`: rules and `Binding`; imports `features` and `grids`, never the reverse; no style format |
| Systems | `isard-system` (`system` and `system-web` merged) | `ports` (`Fetch`, `Clock`, `Tasks`, `ImageDecode`, `Cache`); `web` (a feature); `native` (a feature, optional, or left to `apps/native`: to settle) |
| Systems | `isard-rhi` (the backends merged) | the interface of the graphics API; `wgpu`, `metal`, `vulkan` as features |

The entry points stay outside these levels: `isard-bindings` (one `cdylib` per module loaded apart, in `bindings/`:
`bindings/geodesy` today), the TypeScript SDK, `apps/native` and `tools`.

### Where each shared notion goes

So that a notion with a "what" and a "how" is not written twice, each half has one place. **Proposed (to confirm)**,
with the split.

| Notion | Domain (what, rules) | Technique (how) |
|---|---|---|
| Text | `layers::labels`: what to label, rules, priorities, MapLibre formats | `scene` and `renderer`: SDF, shaping, atlas, on-screen collisions |
| Relief | `layers::relief`: altitudes, the geoid | `renderer`: the draping pass |
| Backdrop | `layers::backdrop`: the body, its atmosphere | `renderer`: the atmosphere and sky passes |
| Fields | `layers::fields`: the field and its meaning; `data::grids`: the values | `scene`: the particles |
| Time | `map::time`: dates, the map's clock, the sun | `graphic-engine::time`: frame, delta, animations |
| Budgets | none | `streaming` (loading, memory); `renderer` (uploads per frame) |
| Service or source | `isard-services`: one request, one response (geocoding, routing, heights, catalog) | none; what the map displays continuously is a source, in `isard-layers` |
| Widgets | `isard-widgets`: the logic (bearing, scale, attributions, range) | none; the drawing is in the entry points |
| Collisions | `map::camera`: the eye above the ground | `renderer`: the labels' collisions on screen |
| Formats | in the module of their data type (MVT, COPC, tileset.json, GRIB2) | `formats`: glTF, meshopt, Draco, KTX2, Basis |

One correction is also proposed: the relief's page table of altitudes belongs to the renderer's page cache, like
every page table; `layers::relief` only says which pages hold altitudes. Otherwise the notion would be in two places.

### The rules that go with them

**Proposed (to confirm)**, with the split.

- **Loaded apart is a build target, not a crate.** The rule "a separate crate for what is loaded apart" (rule 2 of
  [the domain page](./domain)) is revised: a module loaded apart is a `cdylib` target with Cargo features, not a
  library crate. `scripts/build/size.ts` checks the base bundle.
- **Isolation by lint inside a crate**, since the compiler only checks crates:
  - in the engine: `formats` and `shaders` import nothing; `streaming` imports `spatial` and `formats`; `scene`
    imports neither `renderer` nor the RHI; `renderer` may import all of them;
  - in the domain: `map` never imports `isard-layers`, `isard-widgets` or `isard-services`; `isard-layers` does not
    import `isard-services`; a module of `isard-layers` or `isard-analysis` imports a neighbour only through an edge of
    `scripts/lint/trades.json`;
  - `js_sys`, `web_sys`, `std::net` and `std::fs` appear only in `isard-system::{web, native}` and in the RHI's
    backends.
- **Dependencies point down.** Domain, then technique, then systems. The technique receives values (a light
  direction, a delta, typed arrays) and never imports the domain.
- **The `Tasks` port** is platform-neutral: a task is a type and input bytes, it returns output bytes. On the web it
  runs on the SDK's workers, natively on threads.

### Questions of the workshop

Answered at the workshop, with the split (**Proposed (to confirm)**):

| # | Question | Answer |
|---|---|---|
| 2 | How do `map` and the domain modules depend on each other? | `map` defines the traits; `relief` and the other modules of `isard-layers` implement them; `isard-bindings` assembles them. No cycle |
| 3 | Where do Eye-Dome Lighting and draping go? | Generic passes of the renderer; the domain turns them on and sets them |
| 5 | Where do `tileset.json` and COPC pages go? | `layers::city` and `layers::lidar` |
| 6 | Are the systems the outgoing adapters? | Yes; `isard-system` is merged into one crate |

Still open, each with its proposal:

| # | Question | What is at stake | Proposal |
|---|---|---|---|
| 1 | Who decides the order of the work in each frame (load, upload, draw, stop)? | Smoothness | The engine decides; the map tells it what changed |
| 4 | Can a domain module bring its own shader (a viewshed)? | The domains' autonomy against one place that is checked | Yes; the engine checks it and inserts it |
| 7 | Vulkan: start from wgpu-hal, or write everything with ash? | Time against control | wgpu-hal first, ash if a measurement justifies it |
| 8 | Are the names `isard-layers` and `isard-graphic-engine` right? | — | Yes |
| 9 | Natively, does isard provide the network and the disk cache, or the application? | Simplicity against "a visualization API only" | isard by default; the application can bring its own |
| 10 | Do compass, scale and attribution go in `isard-map`? | — | Yes; the minimap and the search optional |
| 11 | Are networks and military symbols data to display rather than analyses? | — | Yes; `isard-analysis` keeps only the computations |

A related question from 25 November is open too: in the browser, does fetching by URL (rasters, tilesets) stay in
isard, or does the application always provide a loader?

## The transition rule

**Decided (26 November 2026).** While `legacy/` and `crates/` live side by side, a change goes to one place:

- **A fix** goes to the legacy code (or the TypeScript package) where the bug is.
- **A new feature** goes to the target when its crate and module exist in `crates/`. Otherwise it goes to the legacy
  code or the TypeScript package, as the rules of [the domain page](./domain) say, and its pull request says in one
  line which vertical slice will port it (for example: "a new raster format: ported with the `isard-layers::xyz`
  slice").

This keeps the product moving without freezing features until the target is complete, and keeps a list, in the pull
requests, of what each slice must carry over.

## Where to go from here

- [Trades, and where their code lives](./domain): the rules of the code as it is, and, subject by subject, its files.
- [Architecture](../architecture): how the parts of today talk, a frame and a tile followed through them.
- `crates/README.md` and `legacy/crates/README.md`: the crates of each side, and where to start.
