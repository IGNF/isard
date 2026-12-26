# The target architecture

isard is being rebuilt, in the same repository, into a target architecture the team worked out in November 2026.
This page is where that target is written down: the crates and their modules, where each shared notion goes, the
rules that go with them, and how code moves from the former base to the target. Each point says whether it is
**Decided** or **Proposed (to confirm)**: a proposed point guides new work and reviews, but it can still change, and
the code is not held to it by a check yet.

The code of today follows the rules of [Trades, and where their code lives](./domain) (rules 1 to 7 describe the
crates, their bindings and the TypeScript package); this page describes where the code goes next. The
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
| **Same repository, two places** | The target's crates are in `crates/`. The former base moved to `legacy/crates/`, deleted on 26 December 2026 (`core`, `engine`, `scene`, `renderers/*`, `tiles3d`, `lidar`, `weather`, `tools`). `isard-geodesy` stays in `crates/` (`crates/domain/geodesy`), unchanged in the target. |
| **One folder per level** | `crates/domain/`, `crates/technique/`, `crates/systems/`: a crate's level is its folder, chosen when it is created (skill `place-the-code`). A level depends only on its own and on those below it, domain → technique → systems, checked by path in `scripts/lint/dependency-rule.ts`; a crate of `crates/` outside these folders fails the lint (decided 27 November 2026). |
| **The new never imports the legacy** | While `legacy/` lived, no crate of `crates/` depended on one of its crates, not even for its tests; the legacy called the new, so that a ported notion replaced its old version at once. What `scripts/lint/dependency-rule.ts` still keeps: no crate of `crates/` depends on `bindings/` or `apps/`, tests included, and no other binding on the page's engine. |
| **Vertical slices** | A notion is ported end to end (data, computation, boundary, drawing), measured against the old version, and its legacy part is deleted in the same pull request. Never a file at a time, never ten notions half ported. |
| **Legacy frozen** | `legacy/` takes fixes only, no new notion. It is deleted once nothing uses it: done on 26 December 2026, its last crate, the page's engine, now the binding `bindings/engine`. |
| **One `SpatialTree`** | COPC, EPT, Potree, 3D Tiles, vector tiles, terrain and rasters are all quadtrees or octrees. Each layer instantiates a common `SpatialTree` instead of having a crate and a traversal per format (below). |
| **WebGPU only, WebGL2 removed** | On the web, isard runs on WebGPU only; the WebGL2 fallback is being removed. This replaces an earlier rule ("WebGL2 for display only, no GPU computing there"). The known risk is Firefox on Linux, where WebGPU is still behind `dom.webgpu.enabled` in release builds. |
| **A visualization API only** | Neither the SDK nor the crates open files or take system paths. Natively, the application does its own I/O and gives isard data, or implements isard's ports (as `apps/native` does for the network). Today `std::fs` appears only in tests and in `apps/native`. |
| **proj4 strings read in geodesy** | No PROJ and no EPSG database. `isard-geodesy` reads proj4 definitions (lcc, tmerc, utm, stere) into its precomputed `Conic` and `Transverse` projections; proj4js stays the fallback for other families. Measured on one million Lambert-93 points, natively: proj4js about 280 ms, proj4rs about 197 ms, isard-geodesy about 41 ms. proj-core was set aside: its 1.1 MB EPSG table is always included and it fails without an EPSG code. |
| **The API generated from Rust** | The public API is declared once in Rust and the TypeScript facade, React, the web component, Python and the reference are generated from it by wasm-facade (`bun run api`, run by `bun run build`). See the skill `generated-api`. |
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
- A tree whose children are computed (vector tiles, terrain, rasters) is kept between frames, not rebuilt at each
  traversal, as Cesium does: a node's children are created when the traversal visits it (the flag "children
  unknown"), and a node without content, not visited for some frames and with no descendant holding content, goes
  back to a free list. A tree rebuilt each time would lose the states it keeps per node (a failure, its backoff, the
  content) *(29 November 2026)*.
- One generic traversal, monomorphized (no `dyn` call per node), modelled on cesium-native's `Tileset::updateView`
  and on 3DTilesRendererJS. It replaces the three traversals of before (the legacy tile selection, deleted in slice 27.0, the 3D
  Tiles' `tileset/traversal.rs`, replaced in slice 20.3, and the point clouds' own traversal, replaced in
  slice 21.2) and is measured
  against them.
- Selection on the GPU (frustum and screen-space error in a compute pass over the columns, a visible list and
  indirect draws, load requests read back one or two frames late) is to be evaluated: it does not exist today, and it
  is adopted only if it measures faster than the CPU traversal at isard's sizes (a few thousand nodes loaded).

## The ten crates

The workshop of 26 November 2026 proposed to go from about twenty crates to ten, each cut into modules. This split is
**Decided (30 November 2026)**, with the places of the shared notions and the rules below; the reasons are in
[Decided 30 November 2026](#decided-30-november-2026), where `networks` and `defense` were moved from
`isard-analysis` to `isard-layers`. The names
`isard-layers` and `isard-graphic-engine` were decided on 29 November 2026 (question 8 below), and both crates exist
since the vector tiles slice began; `isard-data` exists since its second step (the style of each feature,
`isard-data::style`). Each other crate is created by the first slice that needs it.

| Level | Crate | Modules |
|---|---|---|
| Domain | `isard-geodesy` | unchanged; a crate of its own because another team maintains it and it is used without the map |
| Domain | `isard-map` | `map`: the layers, their order; defines the traits `Layer` and `Ground` that the domain modules implement (`map::layer`: the one contract of a layer, its update before a frame, its lists, what it tells of itself; `map::update`: what the map tells its layers before a frame, the tiles it unloads past its memory budget after it; `map::layers`: their order). `camera` (slice 7, `crates/domain/map/src/camera`: the state and its `Pose`, the view of a frame, the globe, the flat views, framing, the tiles in view (`tiles`), the uniforms the renderer reads), `navigation` (`controls`: the gestures, keys and their rates; `flight`: `easeTo`, `flyTo` and the street-level flight; `requests`: the application's camera requests; `api`: the camera methods and option types the SDKs are generated from) and `ground`: the eye kept above the ground, the one implementation for the web, the native app and the Metal window. `time`: ISO and CF dates, the map's clock (play, speed, range), the features' dates (with slice 20), series of steps, the sun's position; it moves forward by the engine's delta. Nothing implements a selection today (picking by ids, #653, is the renderer's); a selection, if wanted, will be decided then |
| Domain | `isard-layers` | `vector_tiles`: MVT read into columns (the layers no style uses skipped undecoded), the cut. `maplibre_style`: the MapLibre style model, its expressions, filters and sprites, translated into the rules and `Binding` of `isard-data::style`; `vector_tiles` and `labels` import it. `city`: extrusions, models, 3D Tiles (tileset.json, b3dm, i3dm, pnts, the adapter). `lidar`: LAS, LAZ, COPC, EPT, Potree, their adapters, the points' style. `fields`: a field and its meaning, vectors, ramps, GRIB2, NetCDF (not only weather). `imagery`: panoramas, projectors. `backdrop`: the body and its atmosphere. `custom`: an application's WGSL layer, at its anchor. `labels`: what to label, the attributes' text, the rules along lines (the merge of line pieces included), priorities, PBF glyphs. `relief`: elevation tiles, the geoid applied. `feature_layers`: the features of `isard-data` placed on the map (anchor, altitude). `coordinate_grids`: the MGRS grid and a projected CRS's grid, which lines and labels a view shows (**Decided (30 November 2026)**: a data type the map displays, with rules of its own (steps, labels), and not features an application brings, so a module of its own rather than `feature_layers`, as the rule of `place-the-code` asks and as OpenLayers' `Graticule` is a layer of its own; the zones, squares and projections stay `isard-geodesy`'s; loaded apart, in `bindings/coordinate-grids`). `xyz`: the adapter and the tile matrix sets of rasters and terrain, the tile archives (PMTiles, MBTiles, GeoPackage tiles), the reprojection grid of sources not in Web Mercator. `networks`: a graph of edges coloured by a value per node that the application computes. `defense`: military symbols and tactical graphics (on `labels`, an edge in `trades.json`) |
| Domain | `isard-widgets` | the logic of the widgets, without DOM: compass (bearing, pitch, back to north), scale (a length at a latitude and in the CRS), coordinates (the position under the cursor, through geodesy), attribution (through the `Layer` trait), time slider (its range and steps from `map::time`), minimap, overlays (markers and popups placed after each frame), search (shows the suggestions of any `Geocoder`). The drawing stays in the SDK (DOM) and in `apps/native`; only the reading of the input events stays there too (the gestures are `map::navigation::controls`). Imports `map`, `services` and `geodesy`; neither `map` nor `layers` imports it |
| Domain | `isard-services` (new) | remote services, one question and one answer each: `geocoding` (`Geocoder`, `ReverseGeocoder`), `routing` (`Router`: routes, isochrones), `elevation` (heights at points without loading tiles), `catalog` (GetCapabilities, OGC API collections); `geoplateforme`, the default implementations. Asynchronous traits over the `Fetch` port; an application can plug its own. The sources of what the map displays (WMTS, WMS, 3D Tiles, LiDAR HD tiles, the Géoplateforme's included) stay in `isard-layers`. Imports `geodesy` and the ports; neither `map` nor `layers` imports it |
| Domain | `isard-analysis` | `visibility` (viewsheds, lines of sight, clipping): the computations, and the draws of a viewshed and of lines of sight prepared for the renderer; street wind (from weather) |
| Technique | `isard-graphic-engine` | `spatial`: the `SpatialTree` alone. `streaming`: the traversal by screen-space error, state transitions, budgets, request limits, priorities and cancellation, LRU, the `Source` trait without implementation; `streaming::budgets`: the GPU memory the layers' tiles share and what is unloaded past it, the loading profiles (requests in flight, uploads' time, fade). `scene`: what to draw, without a GPU (lines, fills, circles, SDF text, particles), the clipping and simplification of lines and rings. `renderer`: the frame function, render preparation, uploads, the frame graph, generic passes (EDL, draping, atmosphere, sky), on-screen collisions and label placement, picking; GPU culling to evaluate. `shaders`: generic WGSL and the hook functions a domain module may fill. `formats`: generic decoders without map meaning (glTF, COLLADA, meshopt, Draco, KTX2, Basis, protobuf, SQLite). `time`: the frame's time read through the `Clock` port, the delta, the animations' clock; no date |
| Technique | `isard-data` | `features`: lines, polygons, points and their attributes in isard's own columns, stable ids; GeoArrow accepted as input, read from the buffers of the table the application brings, without depending on Arrow or arrow-rs. `features::formats`: the feature exchange formats (GeoJSON, KML, GPX, Shapefile, GeoPackage, FlatGeobuf, CSV) read into those columns. `grids`: values on a grid, spatial interpolation (time steps are in `map::time`). `style`: rules and `Binding`; the per-feature layout of each primitive; imports `features` and `grids`, never the reverse. The only formats `isard-data` excludes are style formats (the MapLibre style is in `layers::maplibre_style`) |
| Systems | `isard-system` (`system` and `system-web` merged) | `ports` (`Fetch`, `Clock`, `Tasks`, `ImageDecode`, `VideoDecode`, `Cache`); `web` (a feature); `native` (a feature: the network and the disk cache isard provides by default natively, decided 28 November 2026). **Exists** (`crates/systems/system`, 30 November 2026) with the ports that have a user: `Fetch` (a GET, its priority and timeouts; its body where the platform holds it, the browser's `Uint8Array`, a `Vec` natively, `None` for 204/404/410, or a typed `FetchError`) and `Clock` (the monotonic time in milliseconds and a wait: the frame's budgets, the pause before a retry; slice 27.1); `web`: `Browser` (the worker's or the page's `fetch` and `setTimeout`, a request aborted by its caller's `AbortSignal`, past its timeout or when its future is dropped; no Rust closure left with the browser, so that nothing calls back a module's instance a trap replaced) and `rules` (the page's request headers and allowed origins, shared by the engine's module and the vector tiles'); `native`: `Network` (ureq on the calling thread, its HTTP cache), `Thread`, `block_on`, `local` (slice 27.1, from the former engine's host: the tasks of a thread that never waits, run by `run_tasks`; its clock; its network answering later, `LocalNetwork`, also a `Fetch`), `console` (the standard error; `web::console` in a browser); `fnv1a` and `Answer` (a whole answer, for the former engine's native network port); `Tasks` (December 2026, its first user the vector tiles: `broadcast` of the shared style, `start`, `cancel`, `forget`, `finished`), natively run by `native::threads::Threads`, on the web by `web::tasks::WebTasks` (slice 27.2a: one host for the tasks of every kind, built with its task's name, over the page's `TaskHost`, its pool of workers); `ImageDecode` (December 2026, its first user the raster tiles: an encoded image decoded at a size, straight alpha, its edges read where asked), on the web `web::images` (the response's `Blob` handed to `createImageBitmap`, the edges read by the page's decoding workers), natively `native::images` (the `image` crate on threads, which wake the application). `Cache` (December 2026, its user the native `Network`: bytes read, written and removed by key), `native::cache::DiskCache` and `MemoryCache` |
| Systems | `isard-rhi` (the backends merged) | the interface of the graphics API: the GPU's memory (buffers, tables, images, targets) and the description of pipelines and passes (vertex layouts, topology, depth, stencil, blending), without any layer's material; the backends `wgpu` and `metal` as features (Vulkan goes through `wgpu`). **Exists** (`crates/systems/rhi`, 1 December 2026): `memory` (the `Gpu` port, its handles, `Slots`, `Group`; `Numbers`, a memory without a GPU, behind the `testing` feature), `pipeline` (`Vertices`, `Step`, `Blend`, `Stencil`…), `encode` (the pipelines a module makes, a render pass's commands, which the renderer's walk calls on every backend, and `Commands`: a pass begun on targets of the memory as `PassInto` describes them, with what it keeps (`DepthOps`, `keep_colors`)), `reflect` (what a module's WGSL declares, read by naga only with the `reflect` feature, never in the web's engine); `Gpu::copy_image` (a decoded image of the platform, `ImageSource`, copied into an array's layer: the browser's `ImageBitmap` by `copy_external_image_to_texture` on wgpu, RGBA8 pixels written elsewhere); `wgpu` (its device and frame target, the memory port, a description as wgpu's states, tables and mipmaps, the groups' layouts made from what a module declares) and `metal` (the WGSL translated by naga, the device, the memory port, a description as Metal's states). The renderer walks the lists on both (`isard_graphic_engine::renderer::{frame, encode}`); what a frame does around the walk (targets, effects, kernels, picking, timing) stays in `legacy/crates/renderers/{wgpu,metal}` until the renderer's frame function drives both (slice 5) |

The entry points stay outside these levels: `isard-bindings` (one `cdylib` per module loaded apart, in `bindings/`:
each listed in `bindings/README.md`), the TypeScript SDK, `apps/native` and `tools`.

### Where each shared notion goes

So that a notion with a "what" and a "how" is not written twice, each half has one place. **Decided (30 November
2026)**, with the split.

| Notion | Domain (what, rules) | Technique (how) |
|---|---|---|
| Text | `layers::labels`: what to label, rules, priorities, PBF glyphs | `scene` and `renderer`: SDF, shaping, atlas, on-screen collisions |
| Relief | `layers::relief`: altitudes, the geoid, which pages hold altitudes | `renderer`: the draping pass and its composed pages, the page cache and its page tables |
| MapLibre style | `layers::maplibre_style`: the style read, its expressions, filters, sprites | `data::style`: rules, `Binding`, the per-feature layout; `renderer`: packing into texels |
| Backdrop | `layers::backdrop`: the body, its atmosphere, what a view shows of it | `renderer::backdrop`: the atmosphere, space and sphere draws |
| Shadows and night | `map::time::sun`: where the sun stands; `map::camera::sunlight`: its direction, colors and view | `renderer::shadows`: the darkening pass |
| Application's WGSL layer | `layers::custom`: its anchor | `renderer::custom`: its material, its buffers and draw |
| Fields | `layers::fields`: the field and its meaning; `data::grids`: the values | `scene`: the particles |
| Time | `map::time`: dates, the map's clock, the sun | `graphic-engine::time`: frame, delta, animations |
| Budgets | none | `streaming` (tile selection, requests, memory); `renderer` (uploads and label placement per frame) |
| Service or source | `isard-services`: one request, one response (geocoding, routing, heights, catalog) | none; what the map displays continuously is a source, in `isard-layers` |
| Widgets | `isard-widgets`: the logic (bearing, scale, attributions, range) | none; the drawing is in the entry points |
| Collisions | `map::camera`: the eye above the ground | `renderer`: the labels' collisions on screen |
| Formats | in the module of their data type (MVT, COPC, tileset.json, GRIB2); tile archives in `layers::xyz` | `formats`: glTF, COLLADA, meshopt, Draco, KTX2, Basis, protobuf, SQLite; feature exchange formats in `data::features::formats` |

The workshop had put a "page table of altitudes" in `layers::relief`. It belongs to the renderer's page cache, like
every page table; `layers::relief` only says which pages hold altitudes. Otherwise the notion would be in two places
(decided 30 November 2026).

### The rules that go with them

**Decided (30 November 2026)**, with the split.

- **Loaded apart is a binding crate, not a library crate.** The rule "a separate crate for what is loaded apart"
  (rule 2 of [the domain page](./domain)) is revised: a module loaded apart is a `cdylib` crate of `bindings/`, one per
  WebAssembly file, which only converts and calls (`bindings/README.md`). The notion itself stays a module of its
  library crate, behind a Cargo feature when it is heavy: `tiles3d`, `lidar` and `weather` become modules of
  `isard-layers`, not crates. `scripts/build/size.ts` holds each module's size budget.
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
- **The `Tasks` port** is platform-neutral: a task is input bytes, it returns output bytes, with an optional affinity
  key (decided 28 November 2026, below). Its type is that of its host: one host per kind of task and layer, so a task
  carries no kind field. On the web it runs on the SDK's workers, natively on threads.

### Questions of the workshop

Answered at the workshop with the split, and decided on 30 November 2026 (the reasons in
[their section](#decided-30-november-2026)):

| # | Question | Answer |
|---|---|---|
| 2 | How do `map` and the domain modules depend on each other? | `map` defines the traits; `relief` and the other modules of `isard-layers` implement them; `isard-bindings` and `apps/native` assemble them. No cycle |
| 3 | Where do Eye-Dome Lighting and draping go? | Generic passes of the renderer; the domain turns them on and sets them |
| 5 | Where do `tileset.json` and COPC pages go? | Read in `layers::city` and `layers::lidar`, by each format's adapter; the traversal is in `streaming` |
| 6 | Are the systems the outgoing adapters? | Yes; `isard-system` is merged into one crate |
| 10 | Do compass, scale and attribution go in `isard-map`? | No: in `isard-widgets`, with the minimap and the search; only the logic, the drawing stays in the entry points |
| 11 | Are networks and military symbols data to display rather than analyses? | Yes: `networks` and `defense` are modules of `isard-layers`; `isard-analysis` keeps only computations |

Decided on 28 November 2026 (the details in [the next section](#decided-28-november-2026)):

| # | Question | Answer |
|---|---|---|
| 1 | Who decides the order of the work in each frame (load, upload, draw, stop)? | The engine, on demand, in one frame function; the map only signals what changed |
| 4 | Can a domain module bring its own shader (a viewshed)? | Yes, through hook functions and declared passes, checked by the engine |
| 7 | Vulkan: start from wgpu-hal, or write everything with ash? | Neither: Vulkan through wgpu; ash only if a measurement shows wgpu's CPU cost is too high |
| 9 | Natively, does isard provide the network and the disk cache, or the application? | isard by default, in the `native` feature of `isard-system`; the application can replace them |

Decided on 29 November 2026:

| # | Question | Answer |
|---|---|---|
| 8 | Are the names `isard-layers` and `isard-graphic-engine` right? | Yes, both kept. deck.gl splits the same way: its engine in `@deck.gl/core`, its layers in `@deck.gl/layers` and `@deck.gl/geo-layers`; iTowns calls them `Layer` too. `isard-sources` was too narrow: the crate also holds the style and the labels |

## Decided 28 November 2026

The maintainer decided these points on 28 November 2026, after reading how other engines do the same thing
(MapLibre, Cesium, OpenLayers, deck.gl, loaders.gl, mbgl-native, among others), judged on how readable the code is
for a person and on how fast it runs. They are written in the modules of the split above, decided on 30 November.
The points marked *(29 November 2026)* were decided the next day, with the
table of the vector tiles slice, on the same grounds.

### The frame

The engine orders the work of each frame, and draws a frame only when something asks for one. One frame function,
in `graphic-engine::renderer`, does the work in this order:

1. take the results of the tasks that finished;
2. apply the changes the map signalled;
3. `streaming` selects the tiles and makes its requests, and cancels those no longer wanted;
4. upload to the GPU, under a time budget;
5. place the labels, under a time budget;
6. draw;
7. after the draw, purge the least recently used content and send the new requests.

A next frame is drawn only if a flag is still raised (uploads or a placement left over, a task pending, an
animation). `isard-map` does not run the frame: it only raises change flags (the camera moved, a style or a layer
changed). This follows MapLibre's `Map._render`, and Cesium, which sends its requests after the draw.

**Tile selection.** `streaming` selects the tiles in every frame where the view or the tree changed, and skips it
when the view is identical: one traversal by screen-space error over the `SpatialTree`. No timer drives it: the
250 ms refresh constants of today (`VECTOR_MOVE_REFRESH_MS` in the TypeScript package, `MOVE_REFRESH_MS` natively)
go. Requests are held back in two ways: a tile is requested only once it has been on screen long enough, and a
request no longer wanted is cancelled. Each threshold is one constant in `streaming`.
For vector tiles, the geometric error of a level is the tile's size in metres divided by 724, and a tile is refined
past an error of 1 CSS pixel, as Cesium compares a level's error on screen: this gives exactly today's rule (a tile
refined once it covers more than `2 × TILE_PX` = 724 CSS pixels) inside the common traversal. The hysteresis is a
constant of `streaming`, and any difference from today's selection is written in its characterization test *(29
November 2026)*.

Done for the vector tiles (30 November 2026): `graphic-engine::spatial` and `graphic-engine::streaming`, the adapter
`layers::vector_tiles::source`, the traversal run in step 3 of the frame function (`FrameSource::stream`) on both renderers
(`crates/domain/layers/src/vector_tiles/loading.rs`, the camera's measure of a tile `map::camera::tiles`), the same tiles in the same
order as the former selection on the recorded views (`tests/fixtures/vector-tiles-in-view.json`) and the same requests
over a sequence of views (`tests/fixtures/vector-tiles-streaming.json`, one difference stated). The thresholds:
a request once wanted 200 ms while the view moves (Cesium's foveated delay), cancelled once unwanted 250 ms, 64 in
flight, a retry after 1 s doubled up to 30 s per node, 256 MB of content kept out of view. The other followers of the
view (extrusions, trees, street wind, labels) keep the page's 250 ms until their slices; the worker's two quick
retries of a download stay while its cache of decoded tiles is shared with them.

**Budgets.** Uploads take `UPLOAD_MS`, 4 ms a frame, and always at least one tile so that loading never stops. It
is one total for the frame, shared by every layer, not a budget per layer: today each vector layer has 4 ms and each
raster or 3D Tiles layer 8 or 3 ms, so three layers can take 12 to 24 ms. Cesium also gives its whole load queue one
time slice. The profiles `IMMEDIATE` and `SMOOTH` stay, as two values of that one total *(29 November 2026)*.
Label placement takes 2 ms a step while the camera moves, and is redone in full at most every 300 ms, as MapLibre
does. Both constants are in `renderer`. Whether uploads and placement share one budget or keep two is decided by a
measurement. Done for the uploads that are Rust's (2 December 2026): `streaming::budgets::UPLOAD_MS` is the frame's
total (`Map::start_uploads`) for the rasters, the relief, 3D Tiles and point clouds, still spent in the host's draw;
the vector tiles keep the page's own 4 ms until their arrival is Rust's. The deadline is the legacy `Map`'s (`uploads_until`) until the
uploads are the frame function's own step 4; it goes with it. The labels' placement is one version for both hosts
(`isard_layers::labels::placing::Placement`, `renderer::frame::PLACE_STEP_MS`, 2 December 2026), still run inside the host's
draw after the relief's uploads; it becomes step 5 once the uploads are step 4.

### Tasks and downloads

The task downloads its own data, in the worker, through the `Fetch` port, so that tiles never go through the main
thread. The `Tasks` contract stays "input bytes give output bytes", the type being the host's (one host per kind
and layer), with one optional field: an affinity
key (for a vector tile, the source tile), so that the tasks of one source tile go to the same worker and keep its
cache of decoded tiles. On the web, the one `Tasks` host is `isard_system::web::tasks::WebTasks` (slice 27.2a): built with its task's name, it hands each task to the page's pool (`decoding/task-pool.ts`), whose one worker script loads the module of that name; one protocol (`decoding/tasks.ts`: `start`, `cancel`, `forget`, `broadcast`, a result in 8-byte words), MapLibre's form. The pool sends the tasks of one key to the same worker; natively the key is ignored. Request limits, priorities and cancellation belong to `streaming`, not to `Tasks`.

**The decoded tiles a worker keeps** are its own: a least recently used cache weighed in bytes, per source tile, in
the task of `vector_tiles` (the LRU type of `streaming`). It has one owner and costs no message; the overzoomed tiles
of a source tile find its reading there, without the engine knowing that they share it. `streaming` evicts only the
GPU content *(29 November 2026)*.

Done for the vector tiles (30 November 2026): the `vectors` job's tile is downloaded by the vector tiles module through
`Fetch` (`isard-layers::vector_tiles::download`, its timeouts and its retries), the native application's buildings and
labels through the same function on `isard-system::native`. The source tiles a worker keeps are the vector tiles
module's since slice 27.2b (`isard_layers::vector_tiles::source_tiles`, a least recently used cache weighed in bytes;
`bindings/vector-tiles`' `source` shares a tile's download among the tasks asking for it and aborts it with the last
of them): the `vectors` and `place` tasks are one call of the module each, run by the one task worker on a pool of
their own. The images of a style's
raster sources keep their TypeScript fetch until they go through the `ImageDecode` port (slice 15; through the
module, a request cost 11 to 13 µs more: the port's browser side hands the response's `Blob` to `createImageBitmap`,
as the engine's raster tiles do since slice 12); its retries go to
`streaming`'s one backoff with the tree of the tiles (slice 4).

Done for the vector tiles (5 December 2026, steps 7.1 and 7.2 of slice 5 part 4): each tile is the content of its
node (`SpatialTree<C>::content`), the streaming keeping out of view what it holds and handing back what it lets go to
be freed after the frame; the tile's buffers are made in step 4 of the frame function (`frame::upload`, through
`FrameSource::upload_next`, one tile at least then up to `UPLOAD_MS`) as `renderer::tiles::UploadedTile`, from the
`ReadyTile` the vector tiles layer reads out of the packed tile (`Packed::ready`). A tile uploaded after the step-3
traversal is drawn by the same frame (`Streaming::show_loaded`). The tree and its contents are
held by `isard_layers::vector_tiles::drawn`, whose draw list names each tile's meshes by node. Step 7.3: the draw list is made by
`renderer::tiles::list_draws` over each tile's `DrawnTile` (its node, buffers, parts in view, sorted buckets), its
sublayers' rules and uniform slots from the camera's values given each frame (`TileFrame`), checked against
`tests/fixtures/vector-draws.json`; the flat fills' ids are picking draws of the list on both backends.

Done for decoded meshes (5 December 2026, step 3 of slice 19): a model's or a 3D tile's mesh is uploaded by
`renderer::meshes` (`UploadedMesh::of_primitives`, `of_quantized`, or primitive by primitive from a worker's arrays,
`ReadyPrimitive`; the vertices' layouts in `meshes::vertices`) and its images by `renderer::images` (decoded, KTX2,
or levels a worker transcoded: one path to `Gpu::compressed` on the web and natively), checked against
`tests/fixtures/mesh-uploads.json`. A tile keeps its `UploadedMesh` as its content (`TileContent`, in
`isard_layers::city::tiles3d::layer::tile`), the models layer in its slot (step 4). The bitmaps the browser decodes stay copied by
the wgpu backend: `isard-rhi` copies a bitmap into an array's layer only (`Gpu::copy_image`, the raster tiles' since
slice 12), not yet into a mipmapped image of its own.

Done for the models layer's drawing (6 December 2026, step 4 of slice 19, first part): a model layer is the domain's
`isard_layers::city::models::ModelLayer` (the instances, their paths at the map's time, the glow, the highlight, the clip
played; the instances' floats and those a view shows, culled by `View::frustum`) beside the graphic engine's
`renderer::models::DrawnModel` (the uploaded mesh, the instances' buffer, the palette posed, the uniforms, the draw list),
held together by the map's layer (`isard_layers::city::models::layer`) with the relief under the instances and the drape; checked against `tests/fixtures/model-instances.json`, recorded on the former TypeScript and Rust.
Its file (7 December 2026, step 4, N19) is loaded through the `Tasks` port: `layers::city::models::file::ModelFiles`
starts one task per layer (its input the file's format and URL, `ModelFormat`) and cancels it with the layer; natively
threads run `file::download_and_decode` (the file through `Fetch`, decoded by `formats::gltf::Mesh::from_glb` or, step
5, `formats::collada`, handed over in one buffer of words, `Mesh::to_words`, that the engine reads back), on the web
the page's decoding workers (or the page itself, `workers: false`) decode a glb as a 3D tile and a COLLADA document
into the same words as natively (`bindings/collada`), and hand it back through the page's own call (`taskArrived`, the
task named `model`) until their decoding leaves TypeScript. Since slice 27.2a the page's host is the one web `Tasks`
host (`isard_system::web::tasks::WebTasks`, built with the task's name), given once by `setTasks`. What stays in the
legacy engine for it, `Map::model_files` and the model's arrival, leaves it with slice 27.3b, as `DrawnModel` does. The
page's side, `TaskHost`, stays a TypeScript section of the wasm-bindgen import: wasm-facade generates the facade of
exported classes, not of an interface the page implements.

Step 7.4: a vector tile layer's tasks are the domain's (`isard_layers::vector_tiles::layer::VectorTileTasks`: the
`Tasks` host, the style's version broadcast, the tiles asked under each version, those to restyle, the dispatch of a
frame's work given each node's key and whether its source tile is held). The per-layer maps and the frame steps' loops over them are the domain's too
(`isard_layers::vector_tiles::loading::VectorTileLoading`: `take_results`, `stream`, `upload_next`, `show_labels`,
`dispatch_tasks`), held beside the map's layers and given them at each call; the native application reaches it on wgpu
and on Metal alike, and each host only makes its layer (`add_vector_tiles`: wgpu wraps the layer drawn,
`vector_tiles::drawn`, with its lines' sorting, D2).

**Fetching by URL** (the question of 25 November) stays in isard: given a URL, isard downloads through the `Fetch`
port, in the browser as natively. The application can change the requests (headers, tokens, signed URLs) or replace
the port, as MapLibre's `transformRequest` and `addProtocol`, Cesium's `Resource` and OpenLayers'
`tileLoadFunction` allow.

### Vector tiles and the MapLibre style

- **MVT** is read in `layers::vector_tiles`, straight into columns; a layer that no style uses is skipped without
  being decoded. There is one MVT reader, in Rust, shared by every task: during the transition, the TypeScript tasks
  (labels, raster, trees, wind) read its columns instead of reading the tile again. This is done
  (`isard-layers::mvt`, checked against `@mapbox/vector-tile` by `tests/fixtures/mvt.json`): the columns
  are copied once out of the WebAssembly memory into typed arrays, not viewed in it, since a worker keeps its tiles
  while it reads others and the memory then grows, which would leave the views empty.
- **The MapLibre style** has its own module, `layers::maplibre_style`: the style model, expressions, filters and
  sprites. It translates the style into the rules and `Binding` of `isard-data::style`. `vector_tiles` and `labels`
  import it; the PBF glyphs stay in `labels`. Keeping it apart avoids a cycle between `vector_tiles` and `labels`,
  which both read it, as MapLibre keeps its style specification apart.
- **Per-feature style values** are evaluated on the CPU at the tile's zoom levels and interpolated on the GPU. Each
  primitive (fill, line, circle, text) has a named layout of these values, declared once in Rust in `data::style`,
  instead of today's 32 floats at fixed offsets reused for different meanings. `renderer` packs the values into
  texels.
- **A layer's values that follow the zoom** (`line-dasharray`, `line-translate`, widths, opacities) are evaluated at
  each frame, as MapLibre evaluates its paint properties: `maplibre_style` turns them into zoom curves in the layer's
  rule in `data::style`, and the renderer evaluates the curves at the frame's zoom (step 2 of the frame). `line-cap`
  and `line-join` are evaluated per tile, in the task, at the tile's zoom, as MapLibre's layout properties are *(29
  November 2026)*.
- **Restyling a value that varies per feature** (`setPaintProperty('building', 'fill-extrusion-color', …)`) runs a
  "styles only" task with the same affinity key: it returns only the table of the features' values, the geometry
  staying on the GPU. This is cheaper than MapLibre, which reads the tile again and rebuilds its buffers. A value that
  is constant or follows only the zoom goes through no task *(29 November 2026)*.
- **Picking** a feature of a vector tile reads its properties from the tile's own bytes, as MapLibre and
  maplibre-native do: the task hands over the MVT bytes of the source tile once, without a copy, the layer keeps them
  on the engine's side, and the same Rust reader decodes the touched feature on demand. No copy of the properties per
  tile is kept on the page *(29 November 2026)*.
- **Streets that glow at night** are found by a default predicate of `vector_tiles` on the style's layer ids (the
  option `streets`, as today), documented as a convention of isard for OpenMapTiles and PLAN IGN, since no other
  engine has this notion. The scene receives only a flag per layer *(29 November 2026)*.
- **Buildings of a vector basemap** are extruded one way only: the style's `fill-extrusion` layers, through
  `vectors()`. `extrusions()` on a vector basemap is removed and its callers migrated. For `feature_layers`, the
  values that vary per feature are columns of attributes (`Binding`), not JavaScript callbacks, which cannot cross a
  task.

### Labels

The labels' text is shaped in the labels' task, off the main thread, as MapLibre shapes in its worker: the glyphs'
metrics come from the PBF glyphs, which the task downloads through `Fetch` (the HTTP cache shares them), and the task
gives glyph ids and offsets. The renderer places the glyphs in its atlas when it uploads them, and does the collisions
on screen (above). This holds on one condition, measured with #536: no frame slower *(29 November 2026)*.

### Generic formats

`graphic-engine::formats` holds the generic decoders that give no map meaning to what they read: glTF, COLLADA
(XML, read into the same meshes), meshopt, Draco, KTX2, Basis, and also protobuf (read by MVT and the glyphs) and SQLite (shared by MBTiles and
GeoPackage). The clipping of a line or a ring to a box and the simplification of lines go in `scene`, with the
tessellation; the LRU goes in `streaming`.

### Tile archives

PMTiles, MBTiles and GeoPackage tiles are read in `layers::xyz`. An archive reader answers the bytes of a z/x/y tile,
reading the archive through the `Fetch` port with range requests, as MapLibre's `pmtiles://` protocol does.
`vector_tiles`, the rasters and the terrain ask for a tile's bytes and do not know whether they come from an archive.

**Rasters in another grid** (a tile matrix set in Lambert-93, in longitudes and latitudes, a WMS in its CRS, a COG)
are planned in `layers::xyz::reprojection`: for each Web Mercator tile, a fixed mesh of 17 × 17 points projected
through the `SourceCrs` port (`isard-geodesy` natively, the page's geodesy module in a browser), the source level of
the tile's pixel size, the source tiles it spans and where the mesh falls in their mosaic. A fixed mesh, as Cesium
reprojects, rather than OpenLayers' adaptive triangulation: the same cost for every tile and one loop to read. The
engine plans the tiles it wants itself and downloads their source tiles; the renderer draws each plan (its mesh
textured by the mosaic of the source tiles, into the tile's slot: `Material::RasterReprojection`), on the web and
natively alike. No worker and no TypeScript takes part.

**Vector tiles of a source in another grid** follow the same split: the grid is in `layers::xyz`, with the other
tiles in another grid, and the features recomposed into a Web Mercator tile are in `vector_tiles::regrid` *(29
November 2026)*. Such a source is named by a `regrid:` tile URL that carries its template and its grid; whoever
downloads a vector tile (the SDK's workers through the vector tiles module, the native threads in the tile's task)
reads the source tiles the Mercator tile spans and makes one tile's bytes of them (`mvt::writer`), read,
styled and picked like any other.

### Feature exchange formats

GeoJSON, KML, GPX, Shapefile, GeoPackage, FlatGeobuf and CSV are read in
`isard-data::features::formats::{geojson, kml, gpx, shapefile, geopackage, flatgeobuf, csv}`, one module per format.
Each takes bytes (Shapefile: its files as named bytes, or a zip) and writes the features directly into isard's
columns, with no intermediate list of features and no conversion through GeoJSON. None opens a file. GeoPackage uses
the SQLite reader of `graphic-engine::formats`, the same one as MBTiles. The caller decides which thread runs them.

### Draping

Whatever is draped on a surface (rasters, vectors) is drawn into a composed page per consumer tile: a ground tile, a
3D tile, a batch of extrusions. The page is rendered on the GPU into the shared page cache of virtual texturing
(#503), its mipmaps are made after the composition, and it is composed again only when its fingerprint (what was
drawn into it) changes. Sources not in Web Mercator are reprojected at composition; the reprojection grid is
computed in `layers::xyz` through `isard-geodesy`. When the draping slice lands, today's Canvas 2D raster path and
the prisms are removed.

Defaults until the team says otherwise:
- **Consumers**: the terrain, 3D Tiles, extrusions and models; not point clouds, which no engine we read drapes onto.
- **What**: rasters and vectors in the same composed page, vectors as one more layer of it, drawn on the GPU at twice
  the tile size so that they are as sharp as the Canvas 2D path.
- **How many layers**: no fixed limit, since the composition flattens them; a budget of composed pages per frame and
  in memory instead.
- **Resolution on 3D Tiles**: about one page per primitive at first, as Cesium does; the screen's resolution later,
  with the feedback pass of #503.
- **Borders and time**: 2 to 4 pixels of border per page; a time step and a mask are part of the page's fingerprint.
- **Done when**: the IGN orthophoto and Plan IGN draped on the LiDAR HD elevation and on 3D buildings, with the GPU
  time of the ground constant from 1 to 8 layers and no more than main's with one, the GPU memory lower from 3
  layers, no shimmering at grazing angles and no long task.

### A domain module's shaders

A domain module may bring WGSL in two ways: by filling hook functions that `shaders` publishes with fixed signatures
(for example `filter_color`), and by adding passes that declare what they read and what they produce. The WGSL is
given as values with the resources it reads declared beside it (its uniforms, its textures and their formats), as a
custom material is (`renderer::custom::reflected`): the groups' layouts come from that declaration, never from parsing
the WGSL at run time, so the web's engine ships no shader parser. The backend's own compilation checks the WGSL when
it is registered (WebGPU's compilation messages in a browser, wgpu's validation natively), the engine caches the
compiled shader per (shader, hooks), and never creates it through wgpu's unchecked `trusted` variant. A contract test
checks each declaration against naga's reading of the module (`crates/technique/graphic-engine/tests/shaders.rs`). **Decided (1 December 2026)**, as
the engines do: Cesium's `CustomShader` declares its uniforms and varyings in JavaScript beside the GLSL, Bevy's
`AsBindGroup` its bindings in Rust, MapLibre native its uniform blocks in C++, three.js's TSL makes the WGSL from nodes
whose resources it knows; none parses a shader in the page to find what it binds. A viewshed, for example, is a generic pass
that renders depth from a point, plus a `filter_color` hook that colours what that point sees.

### Vulkan

No wgpu-hal. Vulkan goes through wgpu, as on Linux and Windows today. A backend written with ash goes into
`isard-rhi` only if a measurement of the draw list shows that wgpu's CPU cost exceeds the frame budget; it would then
come with an explicit frame graph for the barriers and a CI run with the Vulkan validation layers.

### Network and disk cache natively

Natively, isard provides the network and a disk cache by default, in the `native` feature of `isard-system`. The
application gives the cache's folder (without one, the cache stays in memory) and may replace `Fetch` or `Cache`
with its own. The cache wraps the network: it has a budget in bytes, evicts the least recently used entries, follows
HTTP `Cache-Control` and `no-store`, revalidates with `ETag`, and serves a stale entry while it revalidates it.
Whether it stores into SQLite or into files with an index is measured when it is ported.

**Exists** (`isard_system::native`, December 2026), in files, without an index: a file per entry, its body then what
is known of it, so that a hit is one file read as before (0.3 µs more in 11 µs, for the time and the last use); a file's
modification time stands for its last use, and the folder is listed only at the start and when what was written passes
the budget, by a thread of its own.
SQLite was not tried: it could only make that read longer, for one dependency more. `Cache` stores bytes by key; the
rules of HTTP stay in the network (`native::cache_rules`), so that an application's own cache does not write them
again. What the decision left open:

- An answer without a lifetime gets RFC 9111's heuristic: a tenth of the time since `Last-Modified`, a week at most;
  an hour when there is no date either, as many tile servers answer.
- A stale answer is given while it is asked again for as long again as it was fresh, a day at most, or for the server's
  `stale-while-revalidate`; never with `no-cache` or `must-revalidate`. Past that the server is asked first.
- When the server does not answer or fails (429, 5xx), the answer kept is given however old, unless `no-cache` or
  `must-revalidate` forbids it: a map seen before is drawn offline. The server then has a second to begin its answer,
  not 30; one that takes longer is asked again by a thread of its own. After a failure, what is kept of that server is
  given without asking it for 10 s, or for its `Retry-After`.
- An answer reached through redirects is kept no longer than they allow; a temporary one (302, 303, 307) without a
  lifetime allows nothing, so that the server is asked each time, and answers 304.
- A range kept from another version of its file than the one the server last named (`ETag`, else `Last-Modified`) is
  asked again, in a later run too: the version is noted in the cache.

## Decided 30 November 2026

The maintainer settled on 30 November 2026 the points the workshop of 26 November had left to confirm, from the notes
of the workshops of 25 and 26 November and from the code of other engines, read in their repositories that day,
judged as before on how readable the code is for a person and on how fast it runs.

### The split into ten crates

The workshop's split is kept as written above: three levels, ten crates, one module per notion. Each crate holds one
kind of code, so that a reader can follow the engine without the map and the widgets without the engine. The other
engines split the same way: deck.gl keeps its engine apart from its layers and its widgets
([`modules/`](https://github.com/visgl/deck.gl/tree/HEAD/modules): `core`, `layers`, `geo-layers`, `widgets`),
CesiumJS publishes its engine and its widgets as two packages
([its packages](https://github.com/CesiumGS/cesium/tree/HEAD/packages) `engine` and `widgets`), iTowns has
[four packages](https://github.com/iTowns/itowns/tree/HEAD/packages), `Main`, `Geographic`, `Widgets` and `Debug`. A
crate is created by the first slice that needs it (skill `port-to-the-target`), not ahead of it.

### The RHI

`isard-rhi` is one crate with its backends as features, `wgpu` and `metal`. Its interface is the port of the GPU's
memory (`Gpu`, in `crates/systems/rhi/src/memory.rs`) and the description of a pipeline by its interface (vertex
layout, topology, depth, stencil, blending, in `crates/systems/rhi/src/pipeline.rs`). The list of the layers'
materials (points, Eye-Dome Lighting, fills…) does not go there: it is in `graphic-engine::renderer`
(`crates/technique/graphic-engine/src/renderer/material.rs`), with the draw lists and the frame graph, or the RHI
would know the layers. `metal` stays: it is the proof that the renderer can be replaced (#529), and
its images are already compared with wgpu's. There is no `vulkan` feature: Vulkan goes through wgpu, and a backend
written with ash comes only on the measurement decided on 28 November.
Others do the same: maplibre-native has one library, its graphics interface in
[`include/mln/gfx`](https://github.com/maplibre/maplibre-native/tree/HEAD/include/mln/gfx) (context, command
encoder, drawable, texture, uniform buffer) and its backends in `src/mln/gl`, `mtl`, `vulkan` and `webgpu`, chosen
when building (`MLN_WITH_OPENGL`, `MLN_WITH_METAL`, `MLN_WITH_VULKAN`, `MLN_WITH_WEBGPU` in its
[`CMakeLists.txt`](https://github.com/maplibre/maplibre-native/blob/HEAD/CMakeLists.txt)); luma.gl's `Device` and its
`webgl` and `webgpu` backends are in one package, `@luma.gl/core`
([`modules/core/src`](https://github.com/visgl/luma.gl/tree/HEAD/modules/core/src), exported as `./webgl` and
`./webgpu`); wgpu itself is one crate whose `metal`, `vulkan`, `dx12`, `gles` and `webgpu` are Cargo features
([`wgpu/Cargo.toml`](https://github.com/gfx-rs/wgpu/blob/HEAD/wgpu/Cargo.toml)). A backend left out of a build
costs nothing in it: the web module carries no Metal code.

### Modules loaded apart

A module loaded apart is a crate of `bindings/`, built as a `cdylib`, one per WebAssembly file, which converts and
calls and computes nothing; the notion stays a module of its library crate, behind a feature when it is heavy (the
rule above). This is the form of `bindings/geodesy` already. CesiumJS also keeps one engine package and runs its heavy
decoders apart, in workers it loads when needed
([`decodeDraco.js`](https://github.com/CesiumGS/cesium/blob/HEAD/packages/engine/Source/Workers/decodeDraco.js),
[`transcodeKTX2.js`](https://github.com/CesiumGS/cesium/blob/HEAD/packages/engine/Source/Workers/transcodeKTX2.js)). A
page pays only for the modules it uses, as today.

### The `Layer` and `Ground` traits

`isard-map` defines the traits `Layer` and `Ground`; the modules of `isard-layers` implement them; `isard-bindings`
and `apps/native` assemble them. `map` never imports `isard-layers`, so there is no cycle, and a reader finds the
contract of a layer in one place. deck.gl defines `Layer` in its engine
([`modules/core/src/lib/layer.ts`](https://github.com/visgl/deck.gl/blob/HEAD/modules/core/src/lib/layer.ts)) and its
layers extend it in the other packages; CesiumJS's `Globe` holds a `terrainProvider`, an interface
([`TerrainProvider.js`](https://github.com/CesiumGS/cesium/blob/HEAD/packages/engine/Source/Core/TerrainProvider.js))
that each terrain implements; iTowns has its base `Layer` in
[`Layer.js`](https://github.com/iTowns/itowns/blob/HEAD/packages/Main/src/Layer/Layer.js) of its `Main` package. A
call through the trait happens once per layer and frame, not per feature or per node.

The trait is `isard_map::map::layer::Layer` (step 27.3a, December 2026; the former base had two, `LayerState` and
`SceneLayer`, in its engine). A frame asks a layer three things: its update (`update(frame, loading)`: what the view
needs loaded, its buffers written through the GPU's memory, its draws listed, within the budgets the map gives it),
its lists (`dispatches`, `lists`), and after the frame what it may let go (`held`, `unloadable`, `unload`:
`map::update::keep_to_budget` unloads the least recently drawn tiles whichever layer holds them). The other methods
are what a layer tells of itself, each with a default (solid, pickable, over the shadows, its drape). The frame a
layer reads is the graphic engine's `LayerFrame`; the relief's altitudes in it are the map's own
(`map::ground::kept::KeptAltitudes`). The map's frame itself (the raster groups, the drape given to each layer) is
walked by the map (`crates/domain/map/src/map/update.rs`, `Map::update`): a raster layer is a layer like the others,
found by `Layer::ground_source`.

### Eye-Dome Lighting

Eye-Dome Lighting is a generic pass of `graphic-engine::renderer`: it reads the depth of what was drawn into it and
darkens the edges. `layers::lidar` turns it on and sets its strength and radius. All the engines read keep it a
screen pass after the points are drawn, apart from their loading: Potree's
[`EDLRenderer`](https://github.com/potree/potree/blob/HEAD/src/viewer/EDLRenderer.js) is a renderer of the viewer that
draws the point clouds into its own target, then composes; CesiumJS's
[`PointCloudEyeDomeLighting`](https://github.com/CesiumGS/cesium/blob/HEAD/packages/engine/Source/Scene/PointCloudEyeDomeLighting.js)
redirects the points' draw commands into its own framebuffer and composes it with a screen quad, set per tileset by
`PointCloudShading`. iTowns' current sources have no Eye-Dome Lighting; its engine holds a generic effect composer
([`c3DEngine.js`](https://github.com/iTowns/itowns/blob/HEAD/packages/Main/src/Renderer/c3DEngine.js)).

### `tileset.json` and COPC pages

Each format's reading and adapter are in its domain module: `layers::city` reads `tileset.json`, b3dm, i3dm and pnts,
`layers::lidar` reads COPC's hierarchy pages; the traversal is the one of `streaming`, which knows only the `Source`
trait. cesium-native has one traversal
([`Tileset.cpp`](https://github.com/CesiumGS/cesium-native/blob/HEAD/Cesium3DTilesSelection/src/Tileset.cpp)) and
one loader per format behind an interface (`TilesetContentLoader`, implemented by `TilesetJsonLoader`,
`ImplicitOctreeLoader`, `LayerJsonTerrainLoader`); 3DTilesRendererJS also separates its traversal
([`traverseFunctions.js`](https://github.com/NASA-AMMOS/3DTilesRendererJS/blob/HEAD/src/core/renderer/tiles/traverseFunctions.js))
from its readers (`src/core/renderer/loaders`: b3dm, i3dm, pnts, cmpt); loaders.gl keeps its readers of 3D Tiles,
COPC and Potree together, apart from any rendering
([`modules/tiles-3d/src`](https://github.com/visgl/loaders.gl/tree/HEAD/modules/tiles-3d/src)).

### The page table of altitudes

`layers::relief` says which pages hold altitudes; the page tables, those of altitudes included, are the renderer's,
in the page cache where draping composes its pages (decided 28 November). Today's page table is already generic: a
tile pool's table, which the draped layers and the 3D Tiles read for altitudes
(`crates/technique/graphic-engine/src/renderer/pages.rs`). A second table in `relief` would write the notion twice. This is the
correction the draping study of 26 November proposed, and a condition of the draping slice.

### Widgets

`isard-widgets` holds only the logic that computes: the bearing and the way back to north, a scale's length at a
latitude and in the CRS, the coordinates under the cursor through `isard-geodesy`, the attributions through the
`Layer` trait, the time slider's range and steps, the minimap's view, where markers and popups go after each frame,
the search's suggestions from any `Geocoder`. The drawing and the gestures stay in the entry points (the DOM in the
SDK, `apps/native`), so the logic is shared by the web, the native application and the generated packages. The
workshop's first idea, these widgets in `isard-map`, is set aside: the search needs `isard-services`, which `map`
never imports. The others also keep widgets apart from their engine: deck.gl in `@deck.gl/widgets`
([`modules/widgets/src`](https://github.com/visgl/deck.gl/tree/HEAD/modules/widgets/src): scale, compass, geocoder,
timeline; its scale widget computes the metres per pixel and a round length beside its drawing), CesiumJS in
[its `widgets` package](https://github.com/CesiumGS/cesium/tree/HEAD/packages/widgets) (`Geocoder`, `Timeline`, `Animation`),
iTowns in [its `Widgets` package](https://github.com/iTowns/itowns/tree/HEAD/packages/Widgets/src) (`Scale`, `Minimap`,
`Navigation`, `Searchbar`), MapLibre in its controls
([`src/ui/control`](https://github.com/maplibre/maplibre-gl-js/tree/HEAD/src/ui/control), whose `scale_control.ts`
computes the distance it shows). A widget's logic runs once after a frame whose camera changed.

### Services

`isard-services` holds the remote services, one question and one answer each, as asynchronous traits over the
`Fetch` port: `Geocoder` and `ReverseGeocoder`, `Router`, heights at points, a catalog. The Géoplateforme's are the
default implementations; an application plugs its own. This is CesiumJS's form: an interface,
[`GeocoderService`](https://github.com/CesiumGS/cesium/blob/HEAD/packages/engine/Source/Core/GeocoderService.js),
in its engine, implemented for Bing, Google, Ion, OpenCage, Pelias and plain coordinates, and the `Geocoder` widget
apart, in its `widgets` package. deck.gl has the same contract (a `Geocoder` type with Google, Mapbox, OpenCage and
coordinates implementations,
[`modules/widgets/src/lib/geocode`](https://github.com/visgl/deck.gl/tree/HEAD/modules/widgets/src/lib/geocode)) but
keeps it in its widgets package; iTowns' `Searchbar` takes a URL and a parser. isard keeps services apart from the
widgets, as CesiumJS does, because routing, heights and the catalog have no widget.

The catalog has no trait: a function per standard (`catalog::wmts`, `catalog::ogc_api`). A trait like
`GeocoderService` stands for a question each provider answers its own way (Bing, Google and Pelias each have their
requests and their answers), so that an application can plug another. A WMTS's capabilities and an OGC API's
collections are the answer of an OGC standard, the same document whoever serves it: there is no provider to swap, only
a URL to give, and a trait would have a single implementation *(decided 30 November 2026)*.

### Networks and defense

`networks` and `defense` are modules of `isard-layers`; `isard-analysis` keeps the computations, visibility and street
wind. The split of 26 November had put them in `isard-analysis`, but the same workshop's answer to question 11 is the
specific decision and came after the table: networks and military symbols are data to display, and analysis keeps
only computations. The code agrees: `addNetwork` draws a graph whose values the application computes
([networks](../layers/networks)), and `defense` draws symbols and tactical graphics. The skill `place-the-code`
agrees too: a data type displayed continuously goes to `isard-layers`. None of the engines read has a network module
or military symbols (milsymbol is a library of its own), so the literature does not weigh here.

### `map.ts`, a thin shell

**Decided 23 December 2026 (D2 of slice 27).** The SDK's `GeoMap` (`packages/typescript/src/map.ts`) keeps only what
the page itself owns: the canvas and its size, the DOM events, the layers' and the page objects' handles. Every option,
setting, getter, event and computation is declared in Rust and generated (`map.api.ts`). `scripts/lint/map-surface.ts`
(in `bun run lint`) holds the written list of `GeoMap`'s hand-written public methods: one outside it fails, and so does
a listed name that no longer exists, so the list only shrinks.

### A map's description compared on the page

**An exception (decided 23 December 2026, D6 of slice 27).** What changes from one map description to the next
(`map.setSpec`, `packages/typescript/src/map/description-state.ts`, and the bindings' `bind/layers.ts`) stays in the
SDK's TypeScript; what it compares is generated: each layer type, its `add…` method, the keys its `setStyle` takes and
those its own setters take, from the Rust declarations (`description = "<type>"` on a map layer,
`map/layer-descriptions.api.ts`), the description's keys from `isard_map::map::api::DescriptionKey`.

The rule was to move the diff into `isard_map::map::description` only if `setSpec` was not slower, the description
crossing once as a JSON text. It is slower by construction: the page compares a layer's data by identity (the same
GeoJSON object, typed array or function is the same at once), and a JSON text has to write it out whole each time.
Measured on the map harness (`bun test`, under load): `setSpec` restyling a fills layer of 5,000 polygons 0.02 ms,
`JSON.stringify` of that description alone 31–37 ms, before any parsing in Rust; reordering 100 described layers
0.2 ms. MapLibre does the same (`diffStyles` in JavaScript, nothing crossing), and deck.gl compares its props in
JavaScript at each `setProps`. Slice 8b.3 had already measured the other way across (reading the page's objects
through js-sys): three times slower.

## The transition rule

**Decided (26 November 2026), `legacy/` deleted since (26 December 2026).** While part of the code is still in the
TypeScript package, a change goes to one place:

- **A fix** goes where the bug is.
- **A new feature** goes to the target when its crate and module exist in `crates/`. Otherwise it goes to the
  TypeScript package, as the rules of [the domain page](./domain) say, and its pull request says in one
  line which vertical slice will port it (for example: "a new raster format: ported with the `isard-layers::xyz`
  slice").

This keeps the product moving without freezing features until the target is complete, and keeps a list, in the pull
requests, of what each slice must carry over.

## Where to go from here

- [Trades, and where their code lives](./domain): the rules of the code as it is, and, subject by subject, its files.
- [Architecture](../architecture): how the parts of today talk, a frame and a tile followed through them.
- `crates/README.md` (the crates, and where to start) and `bindings/README.md` (their entry points, the page's engine among them).
