---
aside: false
pageClass: wide-page
---

# Architecture

This page is reference, to search rather than to read through. To work on isard for the first time, read
[A first change](./contribute/).

<ArchitectureDiagram />

The diagram follows a map in a page. Natively, an application takes the page's and the workers' place (the native
app, `apps/native`: its window, its requests and decoding on threads of its own), and the same engine draws through
wgpu or on Metal without it ([the native app](./guide/native)).

Isard is a map engine in two halves: a **Rust core**, compiled to WebAssembly for a page and natively for an
application, which holds the camera and every layer's state (the engine and its scene, without a GPU) and draws them
through a renderer (wgpu: WebGPU, or Vulkan, Metal and DirectX 12 natively; or Metal without wgpu), and a
**TypeScript SDK**, which owns the page (the canvas, events, overlays, workers, network) and hands the
core what it needs. This page names the pattern, follows the pieces from the outside in, says
how they talk, then follows a frame and a tile through them. The [layout of the repository](./guide/develop#layout)
lists the folders; [trades, and where their code lives](./contribute/domain) states the rules the code is cut by
and says, subject by subject (geodesy, projections, labels…), which files compute, draw and expose it.

Why it is built this way, against what other engines do: [the architecture decisions](./contribute/decisions).

"Engine" names two things here. **The graphic engine** (`isard-graphic-engine`) is the crate that says how to draw. **The
page's engine** (`bindings/engine`, the class `Engine` in JavaScript) is the whole map exported to the page: the camera, the
layers and that graphic engine together. "The engine" alone, in this page, is the page's, or the same crates natively.

## The pattern

A **functional core in an imperative shell**, close to a hexagonal architecture (ports and adapters):

- **The core, pure**: `crates/domain/geodesy`, `crates/domain/map` (the camera and its views; the map's time: dates, steps, clock, sun), `crates/domain/layers`, `crates/domain/analysis`. No
  GPU, no browser, no I/O of their own: what they need of the outside world is handed to them as arguments, and what they
  decide is handed back; a request, a clock or a thread goes through a port of `isard-system` (`Fetch`, `Clock`, `Tasks`)
  that the host implements. Their functions take inputs and return
  outputs, and some keep state in memory (a tree's traversal, a raster's cache, a label's fade), updated by the
  calls as a state machine is by its events: the same calls in the same order give the same state. Given a camera,
  the tiles that arrived and the page's arrays, they compute what is in view, what to load, where the labels go and
  the geometry the GPU gets; `crates/domain/geodesy` holds the domain computations
  they place things by (the bodies' ellipsoids, the geoid, the projections, the meridians' convergence). Tested
  natively (`cargo test`).
- **The engine without a GPU**: `crates/domain/layers` and `crates/domain/map`. The layers' draw lists
  (`crates/domain/layers`, on the renderer's draw lists, materials and graph:
  `isard_graphic_engine::renderer`); the map itself (`crates/domain/map`; with what its layers share, `isard_layers::layered_map`, and as a renderer shows it for every host, `layered_map::view`): its camera and how it moves, its layers and their loading
  within its budgets, the frame prepared in its order, the API a host feeds it with (vector tiles, styles, labels).
  What it asks of a GPU goes through a port (`isard_rhi::memory`: buffers, images, read back) any renderer
  implements.
- **The GPU's adapters**: the two backends of `isard-rhi` (`crates/systems/rhi`: each API's device, memory, pipelines
  and render pass's commands, `encode`), wgpu (WebGPU in the page; Vulkan, DirectX 12 or Metal natively) and Metal
  without wgpu. The page's engine (`bindings/engine`) draws through the first, the native application (`apps/native`)
  through either. Each turns the draw lists and the frame's graph
  into its API's buffers, textures, pipelines and passes, from the same WGSL; they alone hold GPU objects, and draw the
  same frame (the native scenes compared image by image).
- **The browser's and the developer's side**: `packages/typescript`. The API an application calls, the canvas and its
  events, the network, the workers, the formats read.
- **A machine's side**: `apps/tools`, the native command line `isard`. Files read and written around
  `crates/domain/geodesy`: data prepared before the map by the computations the map runs
  ([data prepared before the map](./guide/prepare)).
- **A native window's side**: `apps/native`, the application `isard-native`. The map drawn without a browser
  through its native host's ports (below), one application over `MapView` on every backend: a window and its gestures (winit), the requests and the image decoding on
  threads of its own, OpenFreeMap's tiles read there by the one MVT reader (`isard_layers::mvt`) and cut by
  the same task as the page's workers run (`isard_layers::vector_tiles::task`). Drawn through wgpu or on Metal without it
  (`--backend metal`), and on iOS on Metal (`bun run native:ios`) ([its README](https://github.com/IGNF/isard/tree/main/apps/native)).

**The dependency rule**: dependencies point inwards, domain → technique → systems. `crates/domain/geodesy` depends on
none of the others; `map` on it, `analysis` on both, `layers` on the three; each on the technique (`graphic-engine`,
`data`) and the systems (`rhi`, `system`) as it needs. `bindings/engine`, the engine exported to the page, depends on
those of `crates/`, and nothing depends on it: the native application (`apps/native`) draws through the crates of
`crates/` alone. Nothing depends on `apps/tools` or the application, and no pure crate on wgpu or the browser: neither wgpu, naga, web-sys, js-sys nor wasm-bindgen but behind the features that
build their WebAssembly module (`module`, `js`), which `bun run lint` checks (`scripts/lint/dependency-rule.ts`). The TypeScript reaches the Rust only through the modules' generated bindings
(`src/generated/wasm/`). What can be computed without a GPU belongs in a pure crate, where it is tested without a
browser; a domain computation the map and the data prepared for it share, in `crates/domain/geodesy`.

**The ports.** Explicit where the halves meet: the wasm-bindgen API, the `#[wasm_bindgen] impl Engine` blocks of
`bindings/engine/src` and each format module's `module.rs` (`bindings/tiles3d`, `bindings/points`, `bindings/fields`,
and `crates/domain/layers` for the vector tiles module), typed in the generated declarations. Inside the engine:

- **its host**: what the engine asks of a browser or of a native app. The clock, the tasks of the frame's thread
  and the warnings are `isard-system`'s (`Clock`, `native::local`, `web::console`, `native::console`), called through
  `isard_system::platform`; a raster source's requests and decoded images are `isard_layers::xyz::host`'s trait
  (`RasterHost`), implemented by the page's engine (`bindings/engine/src/cartography/page.rs`) and by `isard_layers::xyz::native`
  ([the engine's host](#the-engine-s-host) below): the rasters
  fetched by `crates/domain/layers/src/xyz/attempt.rs`, the same engine built for the web and natively;
- **its GPU**: the layers' draws in the renderer's lists (`isard_graphic_engine::renderer::draw`), their memory by
  handle through the GPU interface's port (`isard_rhi::memory`), drawn by wgpu and by Metal alike ([the host contract](./contribute/host-contract)).
  Only the page's own WebGPU layers draw through wgpu themselves (`OwnLayer`, `bindings/engine/src/layer.rs`).

Two ports are injected by the page. The engine's tasks (`isard_system::Tasks`: the 3D Tiles contents, the point
clouds' nodes, the model files, the files of grids, the street wind's squares) run on one host the page gives once,
`setTasks` (`bindings/engine/src/engine/tasks.rs`): each kind of task gets that host with its name
(`isard_system::web::tasks::WebTasks`), and a task (`crates/domain/layers/src/city/tiles3d/task.rs` for a 3D Tiles
content) runs on the SDK's task workers through the module of its name (`bindings/tiles3d`, `bindings/points`), or on
the page without them (`src/decoding/task-pool.ts` then loads `decoder.page.js`, a file beside the workers, with the
first task), and comes back by `taskArrived` or `taskFailed`. The raster tiles whose edges are read go through the
loader the page hands the engine, `setTileLoader`, which the engine knows as a `TileLoaderLike` (`decodeImage`,
`decodePixels`, `abort`; the SDK's implementation is the same pool, `src/decoding/task-pool.ts`). Natively
the same tasks run on the application's threads, which fetch the contents through its host's network. Its other needs of its host
are behind ports of the same kind ([the engine's host](#the-engine-s-host)).

### Layers and trades

The code is cut two ways ([the rules, and why](./contribute/domain#the-rules)). **By layer** into crates, the
boundaries Cargo enforces: the domain, the graphic engine and the data, pure; the systems, the only ones that know the
GPU and the browser; what builds on them, the bindings, the command line and the native application; and the SDK in
TypeScript. **By trade** inside each layer: the SDK and the page's engine have a folder per trade, under the same English
name; `isard-layers` has a module per kind of data it displays, each of them a trade's (`scripts/lint/trades.json`), so that a geodesist, a cartographer or someone who knows lidar finds their trade in one place:

```
                    geodesy  services  data  networks  relief  weather  lidar  city  cartography  imagery  defense  analysis
the SDK             packages/typescript/src/<trade>/ and test/<trade>/       + its base: map/, layers/, ui/, react/,
                                                                               bind/, workers/, style/, util/…
the page's engine   bindings/engine/src/<trade> (its exports)          + the frame's host, the page's own layers
the layers (pure)   crates/domain/layers/src/<module>/                    + backdrop, custom, layered_map, maplibre_style,
                                                                               tile_template
crates of a trade   geodesy (owned apart), analysis and services (no data the map displays)
the tools           the command line isard
```

A trade may use another only as `scripts/lint/trades.json` declares, without cycles: cartography uses city (the extruded
buildings, the trees), city uses data (its features); only the base needs no declaration. `bun run lint` checks it
(`scripts/lint/trades.ts`) with the table of the trades in [trades, and where their code lives](./contribute/domain#the-trades).

## The engines

The Rust is cut in three levels, the domain, the technique and the systems, a folder of `crates/` each; what builds on
them is in `bindings/` (the WebAssembly modules, the page's engine first) and `apps/`. Within `crates/domain/layers`, each
kind of data has a module. Another team may own a crate (`geodesy`):
[where the domain code lives](./contribute/domain).

| Crate | What it does |
|---|---|
| `crates/domain/geodesy` | the bodies (Earth, Moon, Mars) and their ECEF and east-north-up frames, the French geoid, the built-in projections (Lambert-93, the CC zones, UTM, the overseas and polar grids) forward and inverse with their meridians' convergence and scale factor, attitudes turned to true north; checked against PROJ (`tests/fixtures/crs.json`, `tests/fixtures/geoid.json`) |
| `crates/domain/map` | the map's state: the camera and its views, how it moves (gestures, keys, `easeTo`, `flyTo`), the ground the eye is kept above, the map's time (dates, steps, clock, sun), the layers' order and what a layer is to the map (the trait `Layer`), and the reading of what `GeoMap.report` recorded |
| `crates/domain/layers` | the data the map displays, a module each: `xyz` (raster tiles: their sources, grids, archives and requests), `vector_tiles` and `mvt`, `labels`, `maplibre_style`, `relief`, `city` (extrusions, models, 3D Tiles, splats, trees and lamps, volumes), `lidar` (point clouds), `fields` (weather and ocean grids, flows), `feature_layers` (lines, fills and circles), `networks`, `imagery` (panoramas, projected photos), `defense`, `coordinate_grids`, `backdrop` (sky and body), `custom` (an application's WGSL), `tile_template` (the URL of a tile from its source's template); each layer's state and its draw list, without a GPU. `layered_map` holds them together for a host |
| `crates/domain/analysis` | the computations on the scene: lines of sight, viewsheds, the clipping volume, the wind through a city's streets |
| `crates/domain/services` | the remote services, one question and one answer each: geocoding, routes and isochrones, altitudes at points, catalogs; the Géoplateforme's by default |
| `crates/domain/widgets` | the logic of the controls, without drawing them: the scale bar, the coordinates' text, the minimap's view |
| `crates/technique/graphic-engine` | how isard draws, without knowing what a map is: the generic formats (glTF, COLLADA, Draco, KTX2, TIFF, SQLite…), the geometry made ready for the GPU, the one tree of tiles and its streaming, the renderer (draw lists, materials, the frame's graph, picking), the WGSL |
| `crates/technique/data` | the features in columns and the exchange formats read into them, the grids of values, the style of each feature per primitive |
| `crates/systems/rhi` | the GPU's interface: its memory, the pipelines and passes described; its backends, wgpu and Metal |
| `crates/systems/system` | the ports to the rest of the outside (requests, clock, tasks, images, videos) and their implementations, the browser's and a native one with its cache on disk |
| `bindings/engine` | the page's engine: the map and its layers exported to JavaScript (a module a trade), the browser as the engine's host, the page's own WebGPU layers, the immersive sessions |
| `apps/native` | the native application: a window over the same crates, without a browser |
| `apps/tools` | the command line `isard`: GeoJSON and GeoTIFF reprojected, altitudes to ellipsoidal heights and back, panorama attitudes to true north, the projections checked against PROJ; each crate played on its own (`inspect`, `tiles`, `draws`) |

It ships as one WebAssembly module per `bindings/` crate, each loaded only when needed (sizes near their budgets in `scripts/build/size.ts`, which `bun run lint` holds them to; `bun run build` prints today's). What each exports: `bindings/README.md`.

| Module                  | Size (gzip) | Loaded                                                                                                                                                                                                                                                                            |
| ----------------------- | ----------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `isard_webgpu_bg.wasm`  | ~1362 KB    | by every map: the engine, 3D Tiles included                                                                                                                                                                                                                                       |
| `isard_points_bg.wasm`  | ~84 KB      | in the decoding workers, with the first point cloud task: its downloads (range requests), the LAZ decoder (COPC, EPT), Potree's DEFAULT nodes                                                                                                                                       |
| `isard_potree_bg.wasm`  | ~176 KB     | in the decoding workers, with the first BROTLI Potree node: the same with Brotli and its dictionary                                                                                                                                                                               |
| `isard_tiles3d_bg.wasm` | ~156 KB     | in the decoding workers, with the first tile of a 3D Tiles layer or a glTF model: its content's task run in one call (downloaded, decoded: b3dm, glb, pnts, meshopt, SPZ; its images decoded and compressed), the engine then only uploading it; a file with Draco, KTX2 or SOG handed to the module with that decoder                                                                  |
| `isard_sog_bg.wasm`     | ~228 KB     | in the decoding workers, with the first SOG file of splats (`addSplats`): the 3D Tiles module with a lossless WebP decoder                                                                                                                                                        |
| `isard_draco_bg.wasm`   | ~107 KB     | in the decoding workers, with the first file the 3D Tiles module hands over with Draco requests: the decoder alone (`draco-core`, `bindings/draco`), the 3D Tiles module running the task again with the geometry; the native engine's decoder too |
| `isard_ktx2_bg.wasm`    | ~461 KB     | in the decoding workers, with the first file of KTX2 images the 3D Tiles module hands over: the 3D Tiles module with `basisu` (Basis Universal's transcoder ported, `bindings/ktx2`); the native engine's too                                                                                                                                      |
| `isard_collada_bg.wasm` | ~99 KB      | in the decoding workers, with the first COLLADA model (`addModels({ format: 'collada' })`): its textures downloaded, the document read by `quick-xml` and `isard-graphic-engine::formats::collada` (`bindings/collada`, the native engine's task too), its images decoded |
| `isard_grid_bg.wasm`    | ~102 KB     | in the decoding workers, with the first GRIB2 or NetCDF file `map.readGrids` reads (its grids to the page) or the first square of `map.addStreetWind` (the potential flow round the buildings)                                                                                        |
| `isard_geodesy_bg.wasm` | ~42 KB      | with the package itself, embedded in it (base64) and compiled the first time a CRS needs it (a map without one never pays for it): the CRSs' projections and their names (`crates/domain/geodesy`, `generated/geodesy/geodesy.ts` generated over it), reading no text; the page alone loads it |
| `isard_vector_tiles_bg.wasm`    | ~280 KB     | in the workers, with the first vector tile: the tiles downloaded (`isard_layers::xyz::download`, HTTP, through `isard-system`'s `Fetch` port), read (`isard_layers::mvt`, the one MVT reader), and those of `vectors()` prepared for the engine in one call (`isard_layers::vector_tiles::prepare`: their features styled by the MapLibre style, cut to the tile, their fills triangulated and their lines in pieces), the main thread only uploading them; a basemap's labels made there too (`isard_layers::labels`: texts shaped, icons laid out, glyph ranges fetched); the trees, lamps and street furniture of a tile placed (`isard_layers::city::placed`) |
| `isard_archives_bg.wasm`        | ~271 KB     | in the page or a worker, with the first `pmtiles://` or `mbtiles://` file: its tiles read in place by range requests and decompressed, a COG's images and values too (`isard_layers::xyz::cog`; `isard_layers::xyz::archive`: PMTiles directories, MBTiles and GeoPackages, their features too, on `graphic-engine`'s SQLite reader), out of the vector tiles module so that a vector map never loads them; the layer of an archive described from its header and its basic style too |
| `isard_nitf_bg.wasm`            | ~155 KB     | in the page or a worker, with the first NITF file (`addNitf`): its images described as raster layers and their tiles made from their blocks (`isard_layers::xyz::nitf` on `graphic-engine`'s `formats::nitf`, the JPEG blocks by `zune-jpeg`), out of the archives module so that a PMTiles or MBTiles file never loads the JPEG decoder |
| `isard_regrid_bg.wasm`          | ~95 KB      | in a worker, with the first tile of a vector source in another grid (`ogcSource` with a `tileMatrixSet`): each Web Mercator tile made from the source's tiles (`isard_layers::vector_tiles::regrid`, the projections `isard-geodesy`'s), out of the vector tiles module so that no other map loads the projections |
| `isard_geodesy_texts_bg.wasm` | ~62 KB | with the package itself, embedded in it (base64) and compiled at the first MGRS, `.prj` or proj4 call: UTM and MGRS, a `.prj`'s CRS, a proj4 definition's parameters (`crates/domain/geodesy`, through `bindings/geodesy-texts`) |
| `isard_imagery_bg.wasm` | ~127 KB | with the package itself, embedded in it (base64) and compiled at the first `parseKlv`, `klvCamera` or panoramas' walk: a video's KLV metadata read and its cameras (a drone video's packets are read by the engine itself), a calibrated panorama set's files read and turned to true north (the page converts the positions through the geodesy module), the walk from panorama to panorama (`crates/domain/layers`, `imagery`, through `bindings/imagery`), apart from the map module so that the first map does not compile them |
| `isard_panoramax_bg.wasm` | ~97 KB | with the package itself, embedded in it (base64) and compiled at the first `panoramaxPicture`, `panoramaxSequence`, `panoramaxPhoto` or `panoramaxPanoramas`: Panoramax's photos and sequences read from its STAC API through the page's `fetch`, with the page's request rules (`crates/domain/layers`, `imagery::panoramax`, through `bindings/panoramax`), apart from the imagery module so that a panorama set, a drone video or a photo does not compile the web fetch and these readers; `panoramaxStyle()` is a text the page builds, no module |
| `isard_report_bg.wasm` | ~75 KB | on the page, with the first `map.report()`: the causes of slowness read in what it recorded (`crates/domain/map`, `report`, through `bindings/report`) |
| `isard_coordinate_grids_bg.wasm` | ~47 KB | on the page, with the first `addMgrsGrid` or `addCrsGrid`: the grids' lines and labels for a view (`crates/domain/layers`, `coordinate_grids`, through `bindings/coordinate-grids`) |
| `isard_ifc_bg.wasm` | ~101 KB | in the decoding workers, with the first IFC model (`addModels({ format: 'ifc' })`): the file's text read, its storeys and elements, their properties (`isard_layers::city::ifc`), beside web-ifc, fetched with it, which meshes the shapes |
| `isard_services_bg.wasm` | ~174 KB | on the page, with the first service asked or at idle beside a search box: geocoding, routes, isochrones, altitudes, catalogs (`crates/domain/services`), their requests written and their answers read, the page downloading them |
| `isard_map_bg.wasm` | ~59 KB | with the package itself, embedded in it (base64) and compiled with the first map: the map's clock, the sun, the layers' order, the widgets' logic (`crates/domain/map`, `crates/domain/widgets`) |
| `isard_features_bg.wasm` | ~226 KB | with the package itself, embedded in it (base64) and compiled with the first features a layer is given: GeoArrow and the exchange formats read into columns, a style's expressions for them (`crates/technique/data`) |
| `isard_defense_bg.wasm` | ~97 KB | with the package itself, embedded in it (base64) and compiled at the first tactical graphic or layer of military symbols (`isard_layers::defense`) |

The engine's network goes through its host: in a page it downloads the rasters and a 3D Tiles layer's tilesets
itself, and says what else it wants (the vector tiles' tasks, the 3D Tiles and point cloud requests the workers fetch), then
receives what arrives; natively it fetches the 3D Tiles' and the point clouds' files too, through the application's
`Network`. Its state is plain Rust (the raster cache, the 3D Tiles tree, styles, placement), in the crates without GPU
so that it can be tested without a browser. WebGPU reads nothing
back at once: picking, what is under a point and the GPU timings come a frame or two later.

### The engine's host

What the engine asks of its host goes through ports: `isard-system`'s for the clock, the tasks and the messages
(`crates/systems/system`), the raster layers' own for a raster source (`crates/domain/layers/src/xyz/host.rs`), implemented
by each host and chosen when the crate is built, so that calls go straight to it (nothing dynamic on a frame's paths
nor in the WebAssembly module):

| Port                                                                                            | In a browser (`cartography::page`)                                                               | Natively (`xyz::native`)                                                                 |
| ----------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------- |
| the clock and the tasks (`isard_system::Clock`; `isard_system::platform::now`, `sleep`, `spawn`)                  | `performance.now()`, the page's timers, its microtasks (`isard_system::web::Browser`)          | `Instant`; the tasks run when the application calls `native::local::run_tasks`           |
| messages (`isard_system::platform::warn`, `error`)                                                                | the console (`isard_system::web::console`)                                                     | the standard error (`isard_system::native::console`)                                     |
| a raster tile's request and its abort (`RasterHost::fetch_encoded_image`, `fetch_bytes`, `Aborts`)  | `fetch` with the page's rules (`setRequestHeaders`, `setAllowedOrigins`), an `AbortController` | the application's `LocalNetwork` (`isard_system::native::local`)                         |
| the image decoder (`RasterHost::decode_image`: `isard_system`'s `ImageDecode` port)                   | `createImageBitmap`, off the main thread; edges read by the decoding workers                   | `isard_system::native::images` (threads, `set_images`)                                   |
| the tiles an application draws (`DrawsTiles`: `addRaster`'s `loader`)                           | the page's function returning a promise                                                        | the application's `Tiles`                                                                |
| a raster's grid where it is not Web Mercator's (`GivesGrid`: `addRaster`'s `grid`)              | its matrices in numbers and its CRS's conversions, the geodesy module's (`PageGrid`)           | a `raster::Grid` made with a CRS of `isard-geodesy`                                      |
| a decoded image copied into a texture (`DecodedImage::source`, `isard_rhi`'s `Gpu::copy_image`) | an `ImageBitmap` (`copyExternalImageToTexture`)                                                | RGBA pixels (`write_array`)                                                              |
| the surface (`gpu::Target`)                                                                     | the canvas                                                                                     | a window's surface, or a texture of its own read back (`NativeMap::headless`, `read_frame`) |

The raster tile loader (`setTileLoader`, `TileLoaderLike`: `decodeImage`, `decodePixels`, `abort`) is the page's port of
the same kind: the tiles whose edges or pixels are read are decoded in the page's workers.

The native application is a host of the same crates: a pool of threads makes its HTTPS requests, with an HTTP cache on disk,
and others decode its images and run the tasks the page gives its workers, through the same code. Each answer wakes the
event loop, which runs the engine's tasks and asks for a frame, one a display refresh at most, as a page's. It draws
through wgpu, or on Metal without it (`--backend metal`). Its tests draw scenes headless and compare them with their
pictures (`apps/native/tests/wgpu.rs`, lavapipe's software Vulkan in the checks, skipped without an adapter), then the
same scenes on Metal with the same pictures (`apps/native/tests/metal.rs`). Only on the web: the immersive sessions
(WebXR), the custom layers the page draws on its own `GPUDevice`, and the images fed from a canvas
([#516](https://github.com/IGNF/isard/issues/516)).

Every WGSL module is assembled in one place, the engine (`isard_graphic_engine::shaders`: a `Shader` each, one source
for every renderer, validated with naga without a GPU as WebGPU takes them and translated to MSL by its tests), made by
wgpu in one place (`isard_rhi::wgpu::encode::WgpuPipelines`) and translated by the Metal backend with naga
(`isard_rhi::metal::shaders`). What each module declares (its groups, their bindings, which entry point reads each) is
read by naga when the code is written, into `isard_graphic_engine::shaders::reflected` (a generated file the tests
check; a custom material's from its description), and the backends make the groups' layouts from it: the web's engine
ships no shader parser. The view's uniforms are the renderer's too (`isard_graphic_engine::renderer::view`).

## The SDK

`packages/typescript` is the npm package. `GeoMap` (`src/map.ts`) is what an application holds; its parts live in
`src/map/`:

| Part                              | Role                                                                                                                                                    |
| --------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `engines.ts`                      | the engine class, made asynchronously (its WebGPU device asked for), and the decoding workers                                                           |
| `frame-loop.ts`                   | frames on demand: a frame is drawn only when something asked for it (a move, a tile, an animation)                                                      |
| `clock.ts`                        | only the frame glue over the page's `MapModel` (bindings/map: the layers' order, the clock and the sun, kept across the page's engines)                 |
| `description-state.ts`            | what changes from one map description to the next (`setSpec`), found and applied on the page ([why on the page](./contribute/decisions#two-exceptions-in-the-sdk))  |
| `overlay-host.ts`                 | markers, popups, panels and controls positioned over the canvas after each frame                                                                        |
| `hover-pick.ts`                   | what is under the pointer, read back a frame or two later without stalling the GPU                                                                      |
| `events.ts`                       | the map's listeners and the events they hear                                                                                                            |
| `canvas.ts`                       | the canvas, its pixel ratio, the label canvas                                                                                                           |
| `layer-spec.ts`                   | a described layer loaded: its data downloaded, an archive or a file read, then added                                                                    |
| `layer-descriptions.ts`           | a described layer that is not declared in Rust (trees); the others by their type in `src/generated/map/layer-descriptions.ts`, with the keys `setStyle` and each setter take |
| `credits.ts`                      | the credits of the layers shown                                                                                                                         |

The map's parts that serve one trade are in its folder: the basemap's layers, a raster's source and the symbols'
glyphs and icons in `cartography/` (`basemap-layers.ts`, `raster.ts`, `glyphs.ts`, `icons.ts`; their atlases packed by
the renderer, `isard_graphic_engine::renderer::glyph_atlas`), the panoramas' files and walk in `imagery/panoramas.ts`,
the viewsheds and the lines of sight in `analysis/`.

The methods a trade adds to the map (`map.addTiles3d` and the like) are not written by hand: they are in
`packages/typescript/src/generated/`, which `bun run api` makes at each build from the trade's `api.rs` (for 3D Tiles,
`generated/city/tiles3d.ts` from `crates/domain/layers/src/city/tiles3d/api.rs`). That folder holds everything generated
of the package and nothing written by hand (`scripts/lint/generated-folder.ts`), under the trades' folder names, the
wasm modules' bindings in `generated/wasm/`; it is not in git. A generated class stands on a hand-written file of the
same path outside it (`city/tiles3d.ts`).

Each `add…` method returns a **layer handle** (a file per kind of layer in its trade's folder: `data/features.ts`,
`cartography/raster.ts`, `city/tiles3d.ts`…; `layers/layers.ts` their base): a thin object holding the layer's id in
the engine and sending it its data and style. The handles survive an engine change: after the GPU was lost (its WebGPU
device), the map creates a new engine and every handle recreates its layer in it.

A generated method that waits for the engine to reach a state (a 3D Tiles layer's `refine` and `bounds`: the tiles of
a box loaded) goes through `Layer.until` in the base: the engine is asked again every 100 ms until it answers. It is
[wasm-facade](https://github.com/IGNF/wasm-facade)'s wait pattern, generated for any layer that declares one.

### Feature layers in columns

Between what the application gives and what the engine draws, the lines, circles and fills use one layout of their
geometry (`src/data/columns.ts`, #502), GeoArrow's: one of three kinds, its multipoint, multilinestring and
multipolygon, the positions in Mercator as 64-bit floats, interleaved (precise to the millimetre anywhere, where the
GPU's 32 bits relative to an origin are made by the engine), the heights apart, and per level an array of offsets into
the next (a feature's polygons, a polygon's rings, a ring's positions).

A GeoArrow table is kept so, in columns (`FeatureColumns`): its geometry read once from its buffers by the features
module (`isard-data::features::formats::geoarrow`, through `bindings/features`) then into Mercator, its attributes
typed columns (`src/data/geoarrow.ts`, without apache-arrow); all typed arrays, it can go to a worker as it is. GeoJSON is kept as the application gave it (`GeoJsonRows`), its geometry made in the same layout when the engine
needs it, then dropped: the features hold it already, a layer keeps no more than they.

Each consumer makes its own form from either: the engine its arrays (a feature per part, from the outermost offsets)
and, from them, its GPU buffers relative to an origin and its style texels (`crates/technique/graphic-engine/src/renderer/feature_tables.rs`); the styles,
filters and `time` each feature's properties; picking a feature by its index (`featureAt`); the export its GeoJSON
(`toGeoJson`). The vector tiles and 3D Tiles keep their own direct path, decoded in the workers for the GPU.

The widgets around the map (`isard/ui`: buttons, scale, search, coordinates, minimap, time, markers, popups, panels) are
`packages/ui`, delivered in the same npm package. They import `isard` as an application does, never a file of the map's
package, so that a web team changes them without touching the map. The map loads them itself in one case, a description
that names some (`controls`). The gestures, the corners the controls go in and the credits stay with the map.

`isard/react` (`src/react/`) is a binding over the same handles: each component adds its layer or overlay when it
mounts, sends the least its props need when they change, and removes it when it unmounts. What a framework binding
needs to decide (which props a layer takes again, which ones make it anew, the order of the layers) is free of React in
`src/bind/`, so that another binding can reuse it.

A notebook drives the map through messages. The Python package `isard-map` (`packages/python`) runs a small page
(`packages/python/js/page.ts`) in a Jupyter widget, its messages the widget's: Python sends the map's options, its layers as plain data
(`map.add`'s options with an id, an option read from the properties as `{ property }`, the values of a ramp) and its
calls; the page keeps the map's layers as Python's (added, their data or values set in place, built again, removed)
and tells the clicks and where the camera stops. isard itself comes from jsDelivr.

## The workers

One worker script, `decoder.worker.js`, keeps the heavy work off the main thread: a pool of workers runs the
tasks the engine and the page start, each by its name (`src/decoding/task-runner.ts`), with the wasm module of its trade
loaded with the first task that needs it. The page computes nothing of them (`src/decoding/task-pool.ts`): it sends each
task to a worker, follows its replies by its number and cancels it. A map runs two pools of that script
(`src/map/engines.ts`):

- **the decoding pool**: the 3D Tiles, glTF, COLLADA and IFC models, the point clouds' nodes, the files of grids and the
  streets' wind, the images and the relief's pixels, the feature layers' files. A task goes to the least busy worker.
- **the tiles' pool** (`MapEngines.tileTasks`): the vector tiles of `vectors()` (`src/cartography/worker/vectors.ts`), the
  trees, lamps and street furniture placed in them (`src/city/worker/placed.ts`), the tiles of a COG and of a NITF
  file. The tasks of one source tile, or of one file, always go to the same worker (`affinity`), which keeps the source
  tile for them, within its share of the memory the map's quality allows. Each vector tile's task takes a turn of the
  worker's event loop of its own once its source tile is there: the tiles cut from it are shown as each is ready.

The results are arrays ready for the GPU, transferred: the main thread only uploads them. Without workers
(`workers: false`) the decoding pool's tasks run in the page, from `decoder.page.js`.

The messages are typed in `src/decoding/tasks.ts`; the request headers of
the page's request rules (`src/util/requests.ts`) are sent to the workers, and to the engine: the headers by URL prefix
(`setRequestHeaders`) that every request carries, and on a closed network the origins allowed (`setAllowedOrigins`):
a request elsewhere is refused before it goes out, the workers reporting theirs to the page on a `BroadcastChannel`,
the engine asking the page's check before each of its own.

## How the parts talk

**The application and the SDK.** Calls one way, events the other. The application calls `GeoMap` (`map.add…`,
`setCamera`, `easeTo`) and the layer handles (`setData`, `setStyle`, `remove`); the map answers through its events
(`map.on('click' | 'move' | 'render' | 'idle' …)`, `src/map/events.ts`) and promises (`layer.ready`, `map.whenIdle()`).
Nothing the application calls draws at once: it asks for a frame.

**The SDK and the engine.** Synchronous wasm-bindgen calls on the main thread, the engine an object the map holds.
In: ids (each layer's, a `u32` the engine gave its handle) and typed arrays (`Float32Array` positions and style floats,
`Uint8Array` masks, `Float64Array` matrices), copied into the engine's memory. Out: numbers, and flat arrays rather
than objects, such as `vectorTileKeys(id)`, three `u32` per tile (z, x, y), in the order they are drawn. `render()` draws the frame
and returns whether tiles are still loading; the engine asks for the next frames itself through the `redraw` callback
given to `Engine.create`. What the GPU must read back is asked in one call and collected in another on a later frame:
`requestPick` returns an id, `pollPick(id)` the answer once the GPU is done (`src/map/hover-pick.ts`).

**The SDK and the workers.** Typed messages: the task workers' one protocol, `src/decoding/tasks.ts` (`start`, `cancel`, `forget`, `broadcast`, and a result in
8-byte words). Each request carries an id, its answer comes back with it, and the page follows it
by that id (`src/decoding/task-pool.ts`). A request no longer wanted is cancelled (a message
with its id: the worker stops its download). The answers' buffers and bitmaps are transferred, not copied:
the decoded vertices, indices and textures change thread without a copy, and the main thread only uploads them. The
engine's build is downloaded and compiled once per page (`src/engine-loader.ts`) and shared by every map of the page;
each worker loads the format module it needs (3D Tiles, point clouds, vector tiles, grids) once, with its first piece
of work.

**The engine and the GPU.** Writes, then one submit a frame. Each frame writes its uniforms and the data that changed
(`queue.write_buffer`, `write_texture`), encodes its passes into one command encoder and submits it at the end
(`bindings/engine/src/engine/frame.rs`); the custom layers split it in two, the page submitting its own work
between, and some uploads (a 3D Tiles tile's, a model's) submit an encoder of their own. On Metal, the renderer does
the same with command buffers: the memory's copies committed first, then the frame's commands
(`crates/systems/rhi/src/metal/memory.rs`, `crates/systems/rhi/src/metal/frame.rs`). Nothing is read back within the frame: a readback is copied into a
buffer, mapped asynchronously (`map_async`) and read a frame or two later, so the CPU never waits for the GPU.

**A 3D Tiles tile through all of them.**

1. The application adds the layer: `map.addTiles3d({ url })` makes a handle, which calls `engine.addTiles3d(url, …)`
   and keeps the id it returns. The map gave the engine where its contents' tasks run once, when it made it:
   `engine.setTasks(host)` (`src/map/engines.ts`).
2. On a frame, the engine's streaming traverses the tree (`crates/technique/graphic-engine/src/streaming.rs`, over the
   tiles read by `crates/domain/layers/src/city/tiles3d/source.rs`, measured by `crates/domain/map/src/camera/volumes.rs`)
   and, for a tile it asks for, starts a task: its URL and placement (`Tiles3dTask`, `crates/domain/layers/src/city/tiles3d/task.rs`),
   handed to the page by `host.start('tiles3d', request, input)`. A task has two numbers: the engine's, `request`, and the
   pool's own, which a map's layers share; `taskHost` (`src/map/engines.ts`) joins them.
3. The page posts a `start` message naming the task `tiles3d` to its least busy task worker
   (`src/decoding/task-pool.ts`). The worker (`src/decoding/task-runner.ts`, `src/city/worker/tiles3d.ts`)
   runs the task in one call of the 3D Tiles module (`runTiles3dTask`: the content downloaded, decoded, its images
   prepared for the GPU by `createImageBitmap`, compressed or KTX2 transcoded). A content with KTX2 images or a SOG file
   is handed back and run again by the module built with that decoder; for Draco geometry, the Draco module decodes the
   geometry alone and the 3D Tiles module runs the task again with it. The worker posts the
   words and images back, transferred. A tile that falls out of view while it loads is given up: the engine cancels its task, the worker
   aborts its download.
4. The page hands them to the engine (`engine.taskArrived('tiles3d', request, words, images, true)`), which asks for a frame (`redraw`).
5. On the next frame, the layer first sorts what arrived (`Tiles3dLayer::receive`,
   `crates/domain/layers/src/city/tiles3d/layer/load.rs`, called by its `take_results`). The frame's upload step then calls
   the layer's `upload`, which sends the tiles to the GPU within the frame's budget (`upload_queued`, same file; those left
   wait for the next frame). The layer's `update` lists the draws; `render()` returns true while
   tiles are still loading, and once none is, the map sends `idle`.

## A frame

The seven steps of a frame, and why they are in that order: [the architecture decisions](./contribute/decisions#the-frame).
What runs in them:

```
 a move, a tile arrived, an animation ──► requestRender()
                                              │ (one frame per animation frame at most)
 frame-loop ──► Engine.render()
                 ├─ the flight stepped and the controls (keys, wheel, inertia) applied (isard_map::navigation);
                 │  camera settled on the relief; tiles in view walked (isard_map::camera::tiles, by isard_graphic_engine::streaming)
                 ├─ labels placed, the top layer first, in one collision grid (isard_graphic_engine::renderer::collisions)
                 ├─ the layers prepared (crates/domain/layers): each its draw list, its memory by handle;
                 │  the dispatches run (a 3D tile's splats sorted and projected)
                 ├─ the frame's graph walked (isard_graphic_engine::renderer::frame::walk over isard_graphic_engine::renderer::graph::FRAME),
                 │  each node encoded by the backend, wgpu or Metal alike, in its order:
                 │    the depths first: the relief's, the sun's map, the scene's, the layers' off-frame targets
                 │      (a point cloud's lit points), the viewsheds' cubes and the projectors'
                 │    the frame: the backdrop (sky, atmosphere, globe), the ground (rasters draped over the relief),
                 │      the layers in their order (features, extrusions, networks, vector tiles, flows, 3D Tiles,
                 │      models, point clouds, custom); the sun's shadows; at night, its blue, then the lights
                 │    the labels above the shadows, the overlays; the features' ids, the effects (viewsheds, swipe)
                 └─ what the scene does not describe yet drawn by the backend at its place (the page's custom layers…)
            ◄── the tiles to request, whether it is still loading
 frame-loop ──► overlays positioned, 'render' / 'idle' events; 'move' when cameraMoved() says the frame drawn moved it
```

Nothing is drawn while nothing changes: the map is idle once every tile in view has arrived and no animation runs
(`idle` event, `layer.ready`).

**Labels.** A vector tile's are made by its task, a GeoJSON symbol layer's by the engine from its style as the page
evaluated it for each feature (`crates/domain/layers/src/labels/features.rs`); both shaped by
`crates/technique/graphic-engine/src/scene/text.rs`: each label comes with its glyphs' quads, its box and, for a text
that follows its line's bends, the line around it. The engine places them
(`crates/domain/layers/src/labels/placement/on_screen.rs`): each anchor projected, its boxes (one per glyph for a curved
text) tested against the grid of 16-pixel cells shared by the symbol layers (`crates/technique/graphic-engine/src/renderer/collisions.rs`), what
fits taken. As MapLibre's, the collisions are worked out again every 300 ms while the camera moves and at once when it
stops; in between, each layer takes its boxes again and only lays out the labels it shows for the new camera (angles,
sizes, glyphs along their line), so a frame of motion costs about what the labels shown cost. A layer whose labels or
style change is placed at once. What a label shows fades in and out over 300 ms (its opacity in a texture the shader
reads), keeping its opacity when a tile brings it again.

## A tile

- **Rasters** (basemaps, WMTS, XYZ, the relief): the engine downloads the images itself and decodes them with the
  browser (`createImageBitmap`); a raster in another grid (Lambert-93) too: the engine plans each Web Mercator tile,
  downloads its source tiles and the GPU draws it from them. The tiles drawn by code (a vector basemap, your `loader`)
  come from the page and its worker.
- **Vector basemaps**: the engine streams the tiles in view and starts a task per tile on the workers; the glyphs of
  the labels are shaped in Rust in the tile's task and the engine places them. Drawn by `vectors()`, a tile
  comes back cut, styled per feature and made ready for the GPU (triangles, line pieces): the engine uploads it and
  draws the style's layers in order over every tile, each tile's fills over the relief held to the ground under it
  (the relief's lowest and highest blocks there), and restyles it without cutting it again. Past the source's deepest
  level, the tiles are cut again from its tiles down to level 18 (overzoom), each by the worker that keeps its source
  tile; a building cut at a tile's edge rises no wall there.
- **3D Tiles and point clouds**: the engine traverses its tree, then starts a task for the content it wants
  (`src/decoding/task-pool.ts`), by priority; a task worker fetches and decodes it; the engine uploads what comes back
  and drops what fell out of view (a budget of points; the map's GPU memory budget, shared by every layer's tiles,
  unloads the tiles drawn least recently past it).

### A vector tile, from the style to the pixel

A vector basemap drawn as geometry (`tiles.vectors()`), followed through the code. Paths in
`packages/typescript/src/` are written from there; the Rust ones from the root.

| #   | Step                                                                                                                                                                                                                                                                                                                                       | Where                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| --- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| 1   | The application asks for vector tiles; the map makes a `VectorTiles` and its workers                                                                                                                                                                                                                                                       | `map.ts` (`vectorTiles`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| 2   | The style is fetched and its sources resolved (its TileJSON fetched) in Rust through the `Fetch` port, in one engine call; archived sources (PMTiles, MBTiles) read by the page                                                                                                                                                            | `cartography/vectortiles.ts`, `cartography/vectortiles/style.ts` (`loadVectorStyle`, `archiveTiles`), `bindings/engine/src/cartography/vectors/style.rs` (`loadVectorStyle`), `crates/domain/layers/src/maplibre_style/load.rs` (`load_style`)                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| 3   | The geometry layer is made: the style layers it draws worked out by the engine, from those the application keeps and its own; its style handed to the engine (`isard_layers::vector_tiles::layer`), which reads its style layers into rules whose values of the zoom are curves; the page's side of its tasks given to the engine, which broadcasts the style its tiles are cut under to every worker once (a version bumped by each change) | `cartography/vectortiles.ts` (`vectors`), `cartography/vectortiles/companions.ts` (`VectorLayerCompanions`: `sendStyle`, `tasks`), `bindings/engine/src/cartography/vectors/style.rs` (`LoadedVectorStyle.drawnLayers`), `cartography/vectors.ts` (`setVectorStyle`, `setLoading`), `bindings/engine/src/cartography/vectors/bindings.rs` (`setVectorTileLayer`, `setVectorTileTasks`, `setVectorTileLoading`), `crates/domain/layers/src/vector_tiles/loading.rs` (`VectorTileLoading::set_layer`), `crates/domain/layers/src/vector_tiles/layer.rs` (`VectorTileLayer`), `crates/domain/layers/src/vector_tiles/rules.rs` (`rules`, `is_street`), `crates/domain/layers/src/maplibre_style/rule.rs` (`rule`), `crates/technique/data/src/style/layer.rs` (`LayerRule`)                                                               |
| 4   | At each frame where the view or the tree changed, the engine traverses the tree of the source's tiles by error on screen: the tiles wanted, those drawn while others load, the requests to make or cancel, the tiles to let go                                                                                                             | `crates/domain/layers/src/layered_map/frame.rs` (`ViewFrame::stream_vector_tiles`), `crates/domain/layers/src/vector_tiles/loading.rs` (`VectorTileStream`), `crates/technique/graphic-engine/src/streaming.rs` (`Streaming::update`), `crates/technique/graphic-engine/src/spatial.rs` (`SpatialTree`), `crates/domain/layers/src/vector_tiles/source.rs` (`VectorTileSource`), the camera's measure of a tile `crates/domain/map/src/camera/tiles.rs` (`TileMeasure`, `StreamedTiles`)                                                                                                                                                                                                                                                 |
| 5   | After the draw, the engine starts a task per tile wanted (its input: the style's version, the tile, how it is cut), cancels those no longer wanted, lets go of the others, through the `Tasks` port; its affinity, the source tile                                                                                                         | `crates/domain/layers/src/vector_tiles/loading.rs` (`VectorTileLoading::dispatch_tasks`: each layer's work, its nodes' keys, its source tiles held), `crates/domain/layers/src/vector_tiles/layer.rs` (`VectorTileTasks::dispatch`), `crates/domain/layers/src/vector_tiles/task.rs` (`VectorTileTask`), `crates/systems/system/src/ports/tasks.rs` (`Tasks`)                                                                                                                                                                                                                                                                                                                                                                           |
| 6   | The page's side of the tasks runs each on the worker that keeps its source tile                                                                                                                                                                                                                                                            | `cartography/vectortiles/companions.ts` (`tasks`, `run`), `decoding/task-pool.ts` (`run`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| 7   | The worker runs its `vectors` task under the style broadcast to it                                                                                                                                                                                                                                                          | `decoding/task-runner.ts` (`run`), `cartography/worker/vectors.ts` (`setVectorStyle`, `runVectors`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| 8   | The tile is downloaded once by the vector tiles module through the `Fetch` port (the worker's `fetch`, its timeouts and its retries in Rust) (a tile of a `pmtiles://` or `mbtiles://` file read by the archives module instead) and read (MVT) into columns; its bytes are kept for the tiles that share it                                             | `bindings/vector-tiles/src/source.rs` (`tile`: the source tiles the worker's tasks share), `crates/domain/layers/src/xyz/download.rs` (`download`), `crates/systems/system/src/web.rs` (`Browser`), `crates/domain/layers/src/mvt.rs` (`decode`)                                                                                                                                                                                                                                                                                                        |
| 9   | In one call of the vector tiles module, its features are styled per feature (the style's expressions and filters compiled once and evaluated as MapLibre evaluates them), cut to the tile in the same order and made ready for the GPU (triangles, line pieces, blocks), copied out into one buffer handed over to the page                | `cartography/worker/vectors.ts` (`runVectors`), `bindings/vector-tiles/src/vector_tiles.rs` (`runVectorTileTask`), `crates/domain/layers/src/vector_tiles/task.rs` (`run`: the same function the native threads run), `prepare.rs` (`prepare`), `styles.rs` (`style_tile`), `cut.rs` (`cut_tile`), `mesh.rs` (`tessellate`), `crates/domain/layers/src/maplibre_style/paint.rs` (`feature_style`), `crates/technique/graphic-engine/src/scene/` (clip, simplification, triangulation, pieces)                                                                                                                                                                                                           |
| 10  | Restyled (`setPaintProperty`, `setLayoutProperty`): the engine's layer says what the change asks (rules alone, its tiles' styles alone, a new cut), broadcasts the style's next version and starts a task of its styles alone per tile drawn or waiting (a tile in flight under the previous version restyled once there)                    | `generated/cartography/vectors.ts` (`setPaintProperty`, generated from `crates/domain/layers/src/vector_tiles/api.rs`), `crates/domain/layers/src/vector_tiles/loading.rs` (`VectorTileLoading::set_property`, `dispatch_tasks`), `crates/domain/layers/src/vector_tiles/layer.rs` (`VectorTileTasks::set_property`, `VectorTileTasks::arrived`, `Restyle`), `crates/domain/layers/src/vector_tiles/task.rs` (`run` with `restyle`), `crates/domain/layers/src/vector_tiles/packed.rs` (`pack_styles`)                                                                                                                                                                                                                  |
| 11  | Back on the page, the tile is handed to the engine in one call; step 4 of the next frame uploads it within the frame's budget and makes it its node's content, drawn by that frame                                                                                                                                                         | `cartography/vectors.ts` (`setTile`), `bindings/engine/src/cartography/vectors/bindings.rs` (`vectorTileArrived`), `crates/technique/graphic-engine/src/renderer/frame.rs` (`upload`, `FrameSource::upload_next`), `crates/domain/layers/src/vector_tiles/loading.rs` (`VectorTileLoading::upload_next`, `upload`), `crates/domain/layers/src/vector_tiles/packed.rs` (`Packed::ready`), `crates/technique/graphic-engine/src/renderer/tiles.rs` (`UploadedTile::upload`), `crates/domain/layers/src/vector_tiles/drawn/tile.rs` (`Tile::new`), its styles packed into the texels its shaders read: `crates/technique/graphic-engine/src/renderer.rs` (`feature_texels`) |
| 12  | Each frame, the layer evaluates its rules at the frame's zoom (`sublayer_at`), the graphic engine makes its draw list over the tiles in view and its sublayers' uniforms from the camera's values, and the backend encodes it with the vector shaders. The fills and lines that lie on the ground are drawn into the ground's pages (`list_pages`), not in the frame's list: look there for a road that is missing                                                                                      | `crates/domain/layers/src/vector_tiles/drawn.rs` (`prepare`, `page_content`, `list_pages`), `crates/technique/graphic-engine/src/renderer/ground_pages.rs` (`GroundPages`), `crates/technique/graphic-engine/src/renderer/tiles.rs` (`list_draws`, `own_slots`, `TileFrame`), `crates/domain/layers/src/vector_tiles/style_layers.rs` (`ground_translation`, `pattern_origin`), `crates/technique/graphic-engine/src/renderer/encode.rs` (`encode_list`), `crates/technique/graphic-engine/src/shaders/layers/vectors/fills.wgsl` and `lines.wgsl`                                                                                                                                                                                                             |

Two things a reader meets on this path:

- **Three files for the vector layer.** `cartography/vectortiles.ts` has the function `vectors()`, which makes the layer.
  `cartography/vectortiles/companions.ts` is the layer's helper, the class `VectorLayerCompanions`: it hands the style's
  layers to the engine and runs on the workers the tasks the engine starts. `cartography/vectors.ts` is the base of the
  layer returned, `VectorLayer`: its handle on the engine's layer of tiles, its sublayers and their styles.
- **One MVT reader.** The workers, the native app and the LiDAR HD index read their vector tiles with
  `isard_layers::mvt` (on the protobuf reader of `isard_graphic_engine::formats`), the first step of the vector tiles'
  task; its styles and its cut follow in the same task.

## Directions

What is still to come in the architecture, each in its issue; what was decided and done, with its reasons, is in
[the architecture decisions](./contribute/decisions).

- **A frame described whole** ([#501](https://github.com/IGNF/isard/issues/501)). The layers make draw lists in the
  renderer's types, and the frame's passes are a graph (`isard_graphic_engine::renderer::graph::FRAME`) walked into nodes
  one renderer draws on every backend. What is left outside is the page's custom layers, drawn by wgpu at their place in
  the graph.
- **More native backends** ([#529](https://github.com/IGNF/isard/issues/529)). Metal without wgpu draws the native
  application's whole map, compared picture by picture with wgpu's: the proof that replacing the renderer means writing
  one backend. What the backends share names no API (the lists, the memory port, the WGSL, which naga writes in MSL,
  SPIR-V and HLSL alike), so that a Vulkan or a DirectX 12 backend can follow if a measure asks for one.
- **Virtual texturing** ([#503](https://github.com/IGNF/isard/issues/503)). Today, each raster source has a texture array,
  least recently used first, and consecutive raster layers are composed into one page a tile
  (`crates/technique/graphic-engine/src/renderer/ground_pages.rs`), so that the ground is one instanced call; the 3D Tiles are
  drawn with their own textures, a draw per tile. The aim is one cache of pages shared by the rasters and the 3D Tiles'
  textures, its loads driven by a low-resolution feedback pass read back as picking is: fewer draws, and loads that follow
  what the screen samples, within WebGPU's limits (256 layers per texture array guaranteed).

## Building and packaging

`bun run build` (`scripts/build/build.ts`) compiles the crates to their modules, generates their bindings
(wasm-bindgen), optimises them (wasm-opt), compiles the package's TypeScript, bundles the worker on its own, and
checks the gzipped sizes against their budgets (`scripts/build/size.ts`): a build over budget fails. The npm package
ships the modules, the worker and the ES modules side by side; `engine-loader.ts` finds them next to itself, at the
`assetsUrl` given, or where the [Vite plugin](./guide/getting-started#with-a-bundler) copied them.

The [develop guide](./guide/develop) has the commands, the tests (Rust natively, TypeScript with `bun test`, the examples
in a headless browser against recorded data) and the release.
