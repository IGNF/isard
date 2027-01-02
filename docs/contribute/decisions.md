# Architecture decisions, and why

What was decided about isard's architecture, and the reasons, so that a choice can be questioned with its arguments in
hand rather than guessed from the code. The structure itself is described elsewhere: the crates and how the parts talk
in [Architecture](../architecture), the rules the code is cut by and the files of each subject in
[Trades, and where their code lives](./domain).

The decisions were made between November and December 2026 by the maintainers and the team of iTowns, from the needs of
IGN's applications and from how other engines solve the same problem (MapLibre, CesiumJS and cesium-native, deck.gl,
OpenLayers, iTowns, Potree), read in their repositories. Two criteria weighed every time: how readable the code is for a
person, and how fast it runs. A decision that no longer holds is changed here, in the pull request that changes the
code.

## The criterion

Each notion appears once. The **technique** says how to draw or compute, without knowing the map's rules: no reference
system, no service, no date, no data format with a map's meaning, no MapLibre style. The **domain** says what to show and by which rules: a
domain module does not rewrite what the engine does, it sets its parameters. The **systems** are what touches the outside
world (network, files, clock, threads, GPU, browser), behind ports.

The technique does know the space it draws in: the Web Mercator square, from 0 to 1, for the ground and what lies on it,
and ECEF for the 3D Tiles. Its shaders are written for these two, so another tiling of the ground would change the
renderer, not only the domain. Two of its modules hold longitudes and latitudes, which are the axes of their data: the
grids of values (`isard-data::grids`), and the particles of a flow (`isard_graphic_engine::scene::flow`). A particle is
moved by a field read on such a grid, in metres a second along its east and north, and is born as often per square
kilometre at every latitude. The projection to Mercator is given to it as a function, by the layer.

## Why Rust, and an engine of its own

- **One implementation for the page, a native application and the command line.** The map, its layers and the renderer
  are the same crates in a page, compiled to WebAssembly, and in `apps/native`. The command line (`apps/tools`) prepares
  files with the projections and the geoid the map uses.
- **Rules checked by the compiler and by Cargo**: a pure crate cannot reach the GPU or the browser, its dependencies say
  so (`scripts/lint/dependency-rule.ts`), and it is tested natively, without a browser.
- **three.js is not the renderer** because the renderer must be replaceable and run without a browser: the same draw lists
  are drawn by wgpu and by Metal without it ([below](#the-gpu-behind-an-interface)). Tiles, relief, projections and labels
  would have been to write on it as well. An application still draws a three.js scene in the map
  ([`isard/three`](../layers/custom)).

### What Rust and WebAssembly cost

Counted in the sources on 31 December 2026, with the engines isard is compared to. Lines are lines of code, without
comments and blank lines. Files on a path are counted by hand, to within a few.

- **A border to write.** For 90,000 lines of Rust in `crates/`, 13,700 lines export and declare it, and 12,700 lines of
  TypeScript are the page's side: 29 % on top. An engine written in JavaScript would keep part of that TypeScript (the
  gestures, the API) and need none of the exports. MapLibre Native's side for Android, in Java, Kotlin and C++, is 32 %
  of its core.
- **Two languages, and more files on each path.** To follow a 3D tile from the call to the screen, one opens 30 files in
  isard, 19 in CesiumJS, 16 in deck.gl. For a raster tile, 23 in isard and 9 in MapLibre GL JS. The border explains 2 to 4
  of these files. Most of the difference comes from how isard cuts its own work, which can be shortened without leaving
  Rust.
- **Copies.** WebAssembly has its own memory. The result of a vector tile is copied three times between the worker and
  the GPU (out of the worker's module, into the engine's, then the upload), where MapLibre GL JS and deck.gl copy it once.
  A 3D tile is copied three times before its upload, where CesiumJS, deck.gl and iTowns copy it once or not at all; they
  parse it on the page's thread, isard in a worker.
- **A build.** Any change of the Rust is compiled before it is seen: the whole build takes 9 to 17 minutes on GitHub's
  machines. A page downloads the engine's module before its first image ([its
  size](../architecture#the-engines)).

What it brings is the list above: one implementation for the page, the native window and the command line, borders the
compiler checks, tests without a browser. It is not a proof of speed. The projections were measured in both languages, and
Rust was faster on most paths, not on all ([the figures](./domain#the-projections-once)). No whole engine was written
twice to compare. For an engine that would only ever run in a page, these costs would weigh more than they do here.

## In one table

| Decision | What it means, and why |
|---|---|
| **Three levels, ten crates** | `crates/domain/`, `crates/technique/`, `crates/systems/`: a crate's level is its folder, and a level depends only on itself and on those below it ([why ten](#ten-crates)). |
| **One tree for every tiled source** | Vector tiles, rasters, relief, 3D Tiles and point clouds are all quadtrees or octrees: one `SpatialTree`, one traversal, and an adapter per format ([below](#one-tree-one-traversal)). |
| **WebGPU only on the web** | No WebGL fallback: two renderers would mean two versions of every shader and pass, and a compute pass usable by one of them only. The known cost is Firefox on Linux, where WebGPU is still behind `dom.webgpu.enabled` in release builds ([turning it on](../guide/devices#firefox-on-linux-turning-webgpu-on)). |
| **A visualization API only** | Neither the SDK nor the crates open files or take system paths: the application does its own I/O and gives isard data, or implements isard's ports. |
| **No PROJ, no EPSG database** | `isard-geodesy` reads proj4 definitions and WKT (Lambert conic, transverse Mercator, UTM, polar stereographic) into its own projections; an application plugs proj4js for the other families. One million Lambert-93 points, natively: proj4js about 280 ms, proj4rs about 197 ms, `isard-geodesy` about 41 ms. proj-core was set aside: its 1.1 MB EPSG table is always included, and it fails without an EPSG code. |
| **The API generated from Rust** | An option, a setting, a getter or an event is declared once, in Rust. [wasm-facade](https://github.com/IGNF/wasm-facade), IGN's generator, writes the TypeScript, React, the web component, Python and the reference from it (`bun run api`), so that they stay consistent. It does not save lines ([the figures](#what-the-generator-costs)). |
| **A replaceable renderer** | The graphics API is behind `isard-rhi`; the Metal backend, without wgpu, proves it ([below](#the-gpu-behind-an-interface)). |
| **One name, one type** | Technical terms stay in English (draw call, frame graph, worker, upload), and two types do not share a name where a reader meets both. |

### What the generator costs

isard's part of the generator (`scripts/build/api/`) is 4,352 lines, and the declarations it reads (`api.rs`) 2,515. It
writes 4,842 lines of TypeScript, and 1,905 of Python with its comments and blank lines (counted as above, on the same
day). isard therefore maintains as many lines as it gets, without counting wasm-facade itself. The scripts that generate
MapLibre Native's style code are 2,230 lines and write 17,138, comments included.

What it brings is consistency: the same names, defaults and documentation in four packages and the reference, checked by
`bun run lint`. Inside, the style of the 3D Tiles, point clouds, networks and flow layers crosses to the engine as
one object, read into the struct that declares it. The rasters' and the symbols' is still passed by position, and an
option of the creation by hand ([one option, followed](./generated-api#one-option-followed)). For these reasons a pattern is not
added for a single class.

Two languages are still maintained: the page's side is written in TypeScript ([what stays
there](#what-stays-in-typescript)), the generator too, and the methods of `GeoMap` that `scripts/lint/map-surface.ts`
lists as `undeclared` are not declared in Rust yet. How the generator works, and how to leave it:
[the API generated from Rust](./generated-api).

## Ten crates

`geodesy`, `map`, `layers`, `analysis`, `services` and `widgets` in the domain, `graphic-engine` and `data` in the
technique, `rhi` and `system` in the systems; their modules are in [the crates' table](../architecture#the-engines).
Each crate holds one kind of code, so that a reader can follow the engine without the map and the widgets without the
engine. The other engines split the same way: deck.gl keeps its engine apart from its layers and its widgets
([`modules/`](https://github.com/visgl/deck.gl/tree/1483a774d71bf3c630513af10110631122f35975/modules)), CesiumJS publishes its engine and its widgets as
packages of their own ([its packages](https://github.com/CesiumGS/cesium/tree/0ee9f6e35177ed43497831e588863faede0c9969/packages)), iTowns has
[four packages](https://github.com/iTowns/itowns/tree/0815003bce43966092c9ee1c1d1b0ac324cfc184/packages), `Main`, `Geographic`, `Widgets` and `Debug`.

- **`isard-geodesy`** is a crate of its own because another team may maintain it, and because it is used without a map.
- **`isard-map` defines what a layer is** (the traits `Layer` and `ReliefAltitude`), the modules of `isard-layers` implement
  them, and the hosts (`bindings/engine`, `apps/native`) assemble them. `map` never imports `layers`, so there is no
  cycle, and the contract of a layer is in one place (`crates/domain/map/src/map/layer.rs`). deck.gl defines
  [`Layer`](https://github.com/visgl/deck.gl/blob/1483a774d71bf3c630513af10110631122f35975/modules/core/src/lib/layer.ts) in its engine and CesiumJS's
  `Globe` holds a [`TerrainProvider`](https://github.com/CesiumGS/cesium/blob/0ee9f6e35177ed43497831e588863faede0c9969/packages/engine/Source/Core/TerrainProvider.js)
  the same way. A frame calls each layer a few times through the trait, never once per feature or
  per node.
- **`isard-layers`** holds the data displayed continuously, a module per type, sources included. Networks and military
  symbols are there: they are data to display. The MGRS grid and a projected CRS's grid are a module of their own
  (`coordinate_grids`), as OpenLayers' `Graticule` is a layer of its own: they have rules (steps, labels) and are not
  features an application brings.
- **`isard-analysis`** keeps the computations on the scene: visibility and street wind.
- **`isard-services`** holds the remote services, one question and one answer each, over the `Fetch` port:
  `Geocoder`, `ReverseGeocoder`, `Router`, heights at points, catalogs. The Géoplateforme's are the default
  implementations, an application plugs its own, as with CesiumJS's
  [`GeocoderService`](https://github.com/CesiumGS/cesium/blob/0ee9f6e35177ed43497831e588863faede0c9969/packages/engine/Source/Core/GeocoderService.js). They
  are apart from the widgets because routes, heights and catalogs have none. The catalog has no trait: a WMTS's
  capabilities or an OGC API's collections are the same document whoever serves them, so there is no provider to swap,
  only a URL to give. What the map displays continuously is not a service but a source, in `isard-layers`.
- **`isard-widgets`** holds only the logic that computes (a scale's length, the text of coordinates, the minimap's
  view), so that the web, the native application and the generated packages share it. The drawing and the reading of the
  gestures stay with the entry points. It is not in `isard-map`, which never imports the services a search needs.
- **`isard-data`** holds the features in columns, the grids and the style per feature, without knowing where they come
  from. GeoArrow is accepted as input, read from the buffers the application brings, without depending on Arrow.

### Modules loaded apart

A module loaded apart is a crate of `bindings/`, a `cdylib` per WebAssembly file, which converts and calls and computes
nothing; the notion stays a module of its library crate, behind a Cargo feature when it is heavy. A page pays only for
the modules it uses, and a notion is not cut into a crate for the way it is loaded. One row of
`scripts/build/modules.ts` says all of a module; the lists that repeat it are written from there. CesiumJS also keeps one engine package
and runs its heavy decoders apart
([`decodeDraco.js`](https://github.com/CesiumGS/cesium/blob/0ee9f6e35177ed43497831e588863faede0c9969/packages/engine/Source/Workers/decodeDraco.js)).

## One tree, one traversal

Every hierarchical source fills a `SpatialTree` (`crates/technique/graphic-engine/src/spatial.rs`): columns with `u32`
indices and no pointer (bounding spheres relative to a 64-bit origin, geometric errors in metres, parents, blocks of
children, contents), so that they can go to the GPU as storage buffers unchanged. One generic traversal
(`crates/technique/graphic-engine/src/streaming.rs`) selects the nodes by their error on screen, monomorphized (no `dyn`
call per node), modelled on cesium-native's
[`Tileset`](https://github.com/CesiumGS/cesium-native/blob/5535c7a87d096f3d319c7686cb761338b314f9e3/Cesium3DTilesSelection/src/Tileset.cpp) and on
[3DTilesRendererJS](https://github.com/NASA-AMMOS/3DTilesRendererJS/blob/11d084ce0038a0a79fc86db747dd36e4086ed5ae/src/core/renderer/tiles/traverseFunctions.js).

- **An adapter per format, a module and not a crate**: its root, its children (computed, read from a `tileset.json` or
  from a COPC page) and how its content loads. The traversal knows only the `Source` trait.
- **A tree whose children are computed is kept between frames** (vector tiles, relief, rasters), as Cesium does: a tree
  built again at each traversal would lose what it keeps per node (a failure, its pause, the content). A branch not
  visited for some time, with nothing loaded under it, goes back to a free list.
- **Vector tiles**: the geometric error of a level is the tile's size in metres divided by 724, a tile refined past an
  error of 1 CSS pixel, which is a tile refined once it covers more than 724 CSS pixels: 512·√2, halfway between two
  levels of tiles 512 CSS pixels wide.
- **Selection on the GPU** (a compute pass over the columns, indirect draws, the requests read back a frame or two late)
  is not done, and has not been measured: neither its time against the traversal on the CPU at isard's sizes, a few
  thousand nodes loaded, nor the delay of the readback in Chrome and in Firefox. It would be adopted only if it measured
  faster.

## The frame

The engine orders the work of a frame, and draws a frame only when something asks for one. One frame function
(`ViewFrame::run` in `crates/domain/layers/src/layered_map/frame.rs`) runs its steps in this order, on every host:

1. take the results of the tasks that finished;
2. apply the changes the map signalled;
3. `streaming` selects the tiles, and says which requests to make and which to cancel;
4. upload to the GPU, under a time budget;
5. place the labels, under a time budget;
6. draw;
7. after the draw, free the content let go and send the new requests.

A layer takes part in steps 1, 3, 4 and 6 through the methods of its contract (`crates/domain/map/src/map/layer.rs`):
`take_results`, `stream`, `upload`, then `update` and `lists` for its draws. The changes and the labels are the map's.
The vector tiles and the point clouds are uploaded one at a time by the frame itself (`ViewFrame::upload`).

The order is close to MapLibre's [`Map._render`](https://github.com/maplibre/maplibre-gl-js/blob/v6.23.1/src/ui/map.ts): the style's changes, the sources' tiles
(`Style._updateSources`), the relief's, the labels (`Style._updatePlacement`), then the draw (`Painter.render`).
Requests sent after the draw are Cesium's: [`Scene.render`](https://github.com/CesiumGS/cesium/blob/0ee9f6e35177ed43497831e588863faede0c9969/packages/engine/Source/Scene/Scene.js) ends with `postPassesUpdate`, which calls
`RequestScheduler.update`.

Two kinds of layers depart from it, on purpose:

- **The 3D Tiles and the point clouds select their tiles, and ask for them, at the start of their `update`**, after the
  uploads and before the draw. A tile just uploaded frees its place among the requests in flight: selected after, the
  next tile is asked for in the same frame, and no other frame is needed once the last tile is there. Selected before,
  each wave of requests would leave one frame later, and each loading would end with one more frame. Cesium orders them so too:
  [`Cesium3DTileset.prePassesUpdate`](https://github.com/CesiumGS/cesium/blob/0ee9f6e35177ed43497831e588863faede0c9969/packages/engine/Source/Scene/Cesium3DTileset.js) processes the tiles that came (`processTiles`), and the tiles are selected later, as
  `Scene`'s `render` updates the primitives.
- **The raster layers make their requests at step 3**, not after the draw: a request starts a download at once and does
  not weigh on the frame.

**An immersive session** draws two views in one frame (`bindings/engine/src/xr.rs`). The results, the uploads, the labels
and what follows the draw run once. The first eye's view selects the tiles; the relief, the raster layers, the 3D Tiles
and the point clouds select again for the second eye, whose outer edge the first does not see. Cesium updates its
primitives once for both eyes (`executeWebVRCommands` in `Scene.js`): one selection here would need a view holding both,
which isard does not make yet.

A next frame is drawn only while something is left to do (uploads, a placement, a task pending, an animation).
`isard-map` does not run the frame: it raises flags (the camera moved, a style or a layer changed).

**Tile selection** runs in every frame where the view or the tree changed, and is skipped when the view is identical. No
timer drives it. Requests are held back in two ways: a tile is asked for once it has been on screen long enough (200 ms
while the view moves: isard's own rule, near Cesium's `foveatedTimeDelay`, which defers the tiles off the screen's center
until 0.2 s after the camera stops, but only additive tiles, or all of them with its skipping of levels of detail on,
off by default: `isPriorityDeferred` in [`Cesium3DTile.js`](https://github.com/CesiumGS/cesium/blob/0ee9f6e35177ed43497831e588863faede0c9969/packages/engine/Source/Scene/Cesium3DTile.js)), and a request no longer wanted is cancelled. Each threshold is one
constant of `streaming`.

### Budgets

Uploads take 4 ms a frame (`UPLOAD_MS`), one total shared by every layer, and always at least one tile so that loading
never stops: a budget per layer let three layers take 12 to 24 ms of a 16.7 ms frame. Cesium also gives its whole load
queue one time slice. Label placement takes 2 ms a step while the camera moves (`PLACE_STEP_MS`), and starts again at
most every 300 ms, as MapLibre's does.

## Tasks and downloads

A tile's task downloads its own data, in the worker, through the `Fetch` port, so that tiles never go through the main
thread. A task is input bytes that give output bytes, with an optional affinity key: the tasks of one source tile go to
the same worker, which keeps the tile decoded for them (a least recently used cache weighed in bytes, that no one else
knows of). On the web a task runs on the SDK's workers, whose one script loads the module of the task's name; natively,
on threads. Request limits, priorities and cancellation belong to `streaming`, not to the tasks.

**Fetching by URL stays in isard**: given a URL, isard downloads through the `Fetch` port, in the browser as natively.
The application can change the requests (headers, tokens, origins allowed), as MapLibre's `transformRequest`, Cesium's
`Resource` and OpenLayers' `tileLoadFunction` allow, or replace the port natively.

**Natively, isard provides the network and a cache on disk by default** (`isard-system`, feature `native`), so that every
application does not write its own; the application gives the cache's folder, and may give its own `Fetch`.

## Vector tiles and the MapLibre style

- **One MVT reader, in Rust** (`crates/domain/layers/src/mvt.rs`), straight into columns; a layer no style uses is skipped
  without being decoded.
- **The MapLibre style has a module of its own**, `maplibre_style`, which `vector_tiles` and `labels` both import, as
  MapLibre keeps its style specification apart: in either of them, it would close a cycle.
- **Per-feature style values** are evaluated on the CPU at the tile's zoom levels and interpolated on the GPU. Each
  primitive (fill, line, circle, text) has a named layout of these values, declared once in `isard-data::style`.
- **A layer's values that follow the zoom** (`line-dasharray`, widths, opacities) become curves, evaluated at each
  frame, as MapLibre evaluates its paint properties. `line-cap` and `line-join` are evaluated per tile, as MapLibre's
  layout properties are.
- **Restyling a value that varies per feature** runs a task that returns only the table of the features' values: the
  geometry stays on the GPU, where MapLibre reads the tile again and rebuilds its buffers.
- **Sources in another grid**: a vector source in Lambert-93 is made into Web Mercator tiles by its own module
  (`vector_tiles::regrid`), then read, styled and picked like any other.

### Picking

A feature of a vector tile gives its properties from the tile's own bytes, kept once per source tile and read again for
the feature touched, as MapLibre does. No copy of the properties per tile is kept.

### Streets lit at night

They are found by a default predicate on the ids of the style's layers (the option `streets`), a convention of isard for
OpenMapTiles and PLAN IGN: no style says which of its lines are lit streets.

## Labels

The labels' text is shaped in the tile's task, off the main thread, as MapLibre shapes in its worker: the task downloads
the glyph ranges and gives glyph ids and offsets. The renderer places the glyphs in its atlas when it uploads them and
does the collisions on screen, for all the layers in one grid.

## Rasters, and tiles in another grid

PMTiles, MBTiles and GeoPackage tiles are read in `isard-layers::xyz`: an archive's reader answers the bytes of a z/x/y
tile through range requests, and what draws the tile does not know it came from an archive.

A raster in another grid (Lambert-93, longitudes and latitudes, a WMS in its CRS, a COG) is planned by the engine: for each
Web Mercator tile, a fixed mesh of 17 × 17 points projected through the source's CRS, the source tiles it spans and where
the mesh falls in their mosaic; the GPU draws it. A fixed mesh, as Cesium reprojects, rather than OpenLayers' adaptive
triangulation: the same cost for every tile and one loop to read.

## Draping

Four words, one meaning each, in the code as here:

- a **page of the ground**: the texture composed for one tile of the ground, which the ground then shows
  (`renderer::ground_pages`, `GroundPages`);
- **page content**: what a layer of fills or lines draws into these pages, over the rasters (`PageContent`);
- a **pool**: the texture array holding a source's tiles, a slot each (`renderer::pages`);
- a **drape**: a raster laid on the faces of a 3D layer (`setDrape`).

Raster layers shown together are composed into one page per tile of the ground, on the GPU, and composed again only when
what is drawn into it changes (its fingerprint). The ground then reads one page a tile, whatever the number of layers, so
that its time on the GPU does not grow with them. Fills and lines are one more layer of the page, drawn at
twice the size of a tile so that they stay sharp on a dense screen. MapLibre
([`RenderToTexture`](https://github.com/maplibre/maplibre-gl-js/blob/v6.23.1/src/webgl/render_to_texture.ts)) and Mapbox
([`src/terrain/terrain.ts`](https://github.com/mapbox/mapbox-gl-js/blob/v3.9.0/src/terrain/terrain.ts), a cached texture of twice the tile) drape on their relief the same way.

| Drawn on | Raster layers | Fills and vector styles | How many | Resolution |
|---|---|---|---|---|
| The ground, flat or in relief | yes | vector styles always; a fill layer (`addFills`) over the relief, on flat ground it goes straight into the frame | any number, one page a tile | the tile's; 512 pixels at least with vectors |
| 3D Tiles, models, extrusions, a vector tiles layer's buildings (`drape`) | yes | no | one raster a layer | the raster's tiles over the mesh |
| Point clouds | no | no | | |

Leaving point clouds out is isard's choice, not a common rule. CesiumJS drapes imagery
on the point tiles of a tileset too ([`Cesium3DTileset.imageryLayers`](https://github.com/CesiumGS/cesium/blob/0ee9f6e35177ed43497831e588863faede0c9969/packages/engine/Source/Scene/Cesium3DTileset.js):
"glTF, B3DM, PNTS, or GeoJSON tile content"); 3DTilesRendererJS drapes on meshes only
([`ImageOverlayPlugin`](https://github.com/NASA-AMMOS/3DTilesRendererJS/blob/11d084ce0038a0a79fc86db747dd36e4086ed5ae/src/three/plugins/images/ImageOverlayPlugin.js)).

- **A 3D layer takes one raster, and no vector style.** Its faces read the raster's own tiles, at the screen's
  resolution, without a page composed for them. Several layers or a vector style would need such a page for each 3D
  tile. By an estimate made on the example `ortho-city`, a page of 512 pixels a tile would be 8 times coarser than today
  (3.1 m a texel against 0.39), and pages as sharp as today would take some 89 MB for each batch of buildings. CesiumJS's
  `imageryLayers`, above, takes several rasters. Pages at the screen's resolution depend on issue #503.
- **The detail follows the camera.** The tiles in view are loaded, finer ones as the camera comes near. Loads are not driven
  by the pages the screen really samples (virtual texturing, as games do it): that is issue #503.
- **The cache.** A source keeps its tiles in a pool of 256 slots at most (`MAX_SLOTS`), the least recently drawn let go
  first. At most 64 pages are composed again in a frame, 4 where vectors are drawn in them (`renderer::ground_pages`).
- **Picking.** A fill drawn into a page is found on the CPU from the ground position clicked (`Layer::pick_ground`), not in its page.
- **Other grids, masks.** A raster in Lambert-93 is reprojected as it arrives (above). A layer may be cut by another
  layer's polygons or by altitudes as it is drawn into its page (`PageMask`).

The page tables, those of the altitudes included, are the renderer's (`renderer::pages`); `isard-layers::relief` only says
which pages hold altitudes. A second table there would write the notion twice.

## Shaders

**A domain crate brings WGSL in one way: geometry with a material of its own** (`CustomMaterial`,
`GroundMaterial`, `crates/technique/graphic-engine/src/renderer/custom.rs`), described at run time and drawn on wgpu and
on Metal. An application's layer uses it (`isard_layers::custom`, `addShaderLayer` in the page).

**Every other shader is in the graphic engine**, a trade's too. A tint over the finished frame fills the hook
`filter_color`, whose signature is fixed (`crates/technique/graphic-engine/src/shaders/shared/filter.wgsl`), and a pass is
a step of the frame's graph; but the shaders (`Shader`), the materials and the graph's steps (`FRAME`) are closed lists of
the engine, so a domain crate can add to none of them. The viewshed is the example to follow: its depth pass and its tint
are in `crates/technique/graphic-engine/src/renderer/viewshed.rs` and
`crates/technique/graphic-engine/src/shaders/analysis/viewshed/`, its observers and their settings in `isard-analysis`.

The resources a module of WGSL reads are declared beside it, never found by parsing the WGSL in the page: the web's
engine ships no shader parser. A test checks each declaration against naga's reading of the module
(`crates/technique/graphic-engine/tests/shaders.rs`). The engines read do the same: Cesium's `CustomShader` declares its
uniforms beside the GLSL, Bevy's `AsBindGroup` its bindings in Rust, MapLibre native its uniform blocks in C++.

**Eye-Dome Lighting** is a generic pass of the renderer, which a point cloud turns on and sets: Potree's
[`EDLRenderer`](https://github.com/potree/potree/blob/b58a590ed6f1d2d19378f381149539b57f88416f/src/viewer/EDLRenderer.js) and CesiumJS's
[`PointCloudEyeDomeLighting`](https://github.com/CesiumGS/cesium/blob/0ee9f6e35177ed43497831e588863faede0c9969/packages/engine/Source/Scene/PointCloudEyeDomeLighting.js)
are passes of the screen too, apart from the points' loading.

## The GPU behind an interface

`isard-rhi` is one crate with its backends as features, `wgpu` and `metal`. Its interface is a port of the GPU's memory
(`crates/systems/rhi/src/memory.rs`) and the description of a pipeline (`crates/systems/rhi/src/pipeline.rs`). It knows no
layer: the materials are the graphic engine's. maplibre-native has one graphics interface
([`include/mln/gfx`](https://github.com/maplibre/maplibre-native/tree/2c0dd080675b03c4964edec34a74a145b21bb6ce/include/mln/gfx)) and its backends chosen when
building; wgpu itself is one crate whose APIs are Cargo features. A backend left out costs nothing: the web module carries
no Metal code.

- **Metal without wgpu stays**: it proves that the renderer can be replaced ([#529](https://github.com/IGNF/isard/issues/529)),
  its pictures compared with wgpu's.
- **Vulkan goes through wgpu**, on Linux and Windows. A backend written with ash would come only if a measurement of the
  draw list showed that wgpu's CPU cost exceeds the frame's budget, with an explicit frame graph for the barriers and the
  Vulkan validation layers in the checks.

## What stays in TypeScript

`packages/typescript/src` holds some 19,000 hand-written lines, comments and blank lines included (end of 2026), and by an estimate made file by file about
four fifths of them handle what belongs to the page. WebAssembly
[reaches the browser's APIs through JavaScript only](https://hacks.mozilla.org/2026/02/making-webassembly-a-first-class-language-on-the-web/):
written in
Rust, this code would make the same calls through generated JavaScript.

| What | Where | Why it stays |
|---|---|---|
| The canvas, the gestures, the frame loop, the overlays, WebXR | `map.ts`, `map/` | browser objects and their events |
| The workers | `decoding/`, the `worker/` folders | `postMessage`, buffers transferred |
| The modules' loading | `engine-loader.ts`, `*/module.ts` | addresses a bundler must find written in the source |
| The features an application gives | `data/` | the page's own objects read one by one; handing them to Rust would copy them |
| React, the web component, the widgets' DOM | `react/`, `element.ts`, `packages/ui` | another library's objects, the page's elements |
| Video, images, panoramas' files, downloads | `imagery/`, `util/` | the browser's decoders and `fetch`, with the page's request rules |

What could still move is the rest: declarations the generator can write, a few rules that belong in Rust, some
repeated code.

## Two exceptions in the SDK

The rule is that the SDK computes nothing: `GeoMap` (`packages/typescript/src/map.ts`) keeps what the page itself owns, the
canvas and its size, the DOM's events, the handles of the layers. The options, settings, getters and events are declared in
Rust and generated, but for those `scripts/lint/map-surface.ts` lists as `undeclared` (`pick`, `memory`, `report`,
`projected`…): written by hand, they do not reach Python by themselves. The same file holds the whole list of `GeoMap`'s
hand-written public methods: one outside it fails, and so does a listed name that no longer exists.

**A map's description is compared on the page** (`map.setSpec`, `packages/typescript/src/map/description-state.ts`). In
Rust, it would have to cross as a JSON text at each call, where the page compares a layer's data by identity. Restyling a
layer of 5,000 polygons takes 0.02 ms with `setSpec`; writing that description as JSON alone takes 31 to 37 ms. MapLibre
([`diffStyles`](https://github.com/maplibre/maplibre-gl-js/blob/v6.23.1/src/style/style.ts)) and deck.gl compare in JavaScript too. What is compared is generated: the layer types, the keys their
setters take.

**The widgets' DOM** is the SDK's: only what a widget computes is in `isard-widgets`.
