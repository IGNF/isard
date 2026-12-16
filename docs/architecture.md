---
aside: false
pageClass: wide-page
---

# Architecture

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

**Legacy and target.** This page describes the code as it runs today: the former base in `legacy/crates/` (frozen:
fixes only) and the TypeScript package. The code is moving, in vertical slices, to a target architecture whose
crates are in `crates/` and never depend on `legacy/`; [the target architecture](./contribute/target) says what it
holds, what is decided (one `SpatialTree` for every tiled source, WebGPU only, an API generated from Rust) and what is
still proposed.

## The pattern

A **functional core in an imperative shell**, close to a hexagonal architecture (ports and adapters):

- **The core, pure**: `crates/domain/geodesy`, `crates/domain/map` (the camera and its views; the map's time: dates, steps, clock, sun), `legacy/crates/core`, `crates/domain/analysis`. No
  GPU, no browser, no I/O: they read no file, make no request and read no clock; what they need of the outside world
  is handed to them as arguments, and what they decide is handed back. Their functions take inputs and return
  outputs, and some keep state in memory (a tree's traversal, a raster's cache, a label's fade), updated by the
  calls as a state machine is by its events: the same calls in the same order give the same state. Given a camera,
  the tiles that arrived and the page's arrays, they compute what is in view, what to load, where the labels go and
  the geometry the GPU gets; `crates/domain/geodesy` holds the domain computations
  they place things by (the bodies' ellipsoids, the geoid, the projections, the meridians' convergence). Tested
  natively (`cargo test`).
- **The engine without a GPU**: `legacy/crates/scene` and `legacy/crates/engine`. The layers' draw lists and the
  frame's walk (`legacy/crates/scene`, on the renderer's draw lists, materials and graph:
  `isard_graphic_engine::renderer`); the map itself (`legacy/crates/engine`): its camera and how it moves, its layers and their loading
  within its budgets, the frame prepared in its order, the API a host feeds it with (vector tiles, styles, labels).
  What it asks of a GPU goes through a port (`isard_rhi::memory`: buffers, images, read back) any renderer
  implements.
- **The GPU's adapters**: `legacy/crates/renderers/wgpu` (the browser's WebGPU, and Vulkan, DirectX 12 or Metal
  natively) and `legacy/crates/renderers/metal` (Metal without wgpu), on the backends of `isard-rhi`
  (`crates/systems/rhi`: each API's device, memory, pipelines and render pass's commands, `encode`). Each turns the draw lists and the frame's graph
  into its API's buffers, textures, pipelines and passes, from the same WGSL; they alone hold GPU objects, and draw the
  same frame (the native scenes compared image by image).
- **The browser's and the developer's side**: `packages/typescript`. The API an application calls, the canvas and its
  events, the network, the workers, the formats read.
- **A machine's side**: `apps/tools`, the native command line `isard`. Files read and written around
  `crates/domain/geodesy`: data prepared before the map by the computations the map runs
  ([data prepared before the map](./guide/prepare)).
- **A native window's side**: `apps/native`, the application `isard-native`. The engine driven without a browser
  through its native host's ports (below): a window and its gestures (winit), the requests and the image decoding on
  threads of its own, OpenFreeMap's tiles read there by the one MVT reader (`isard_layers::vector_tiles::mvt`) and cut with the core's
  code (`cartography::vector_tiles`), as the page's workers do theirs. Drawn through wgpu or on Metal without it
  (`--backend metal`), and on iOS on Metal (`bun run native:ios`) ([its README](https://github.com/IGNF/isard/tree/main/apps/native)).

**The dependency rule**: dependencies point inwards. `crates/domain/geodesy` depends on none of the others, and the others
on it for the domain (`core`, `scene`, `engine`, `lidar`, `renderers/wgpu`, `tools`); `lidar` and `weather` depend on
`core`; `scene` on `core`, `geodesy`, `weather` (the flows), `isard-layers` (the models and the 3D Tiles' meshes, read by
its `city::tiles3d`) and `lidar` (the point clouds' style and points); `engine` on `core`, `scene`, `geodesy` and
`isard-layers`;
`renderers/wgpu` on the engine and the pure crates, `renderers/metal` on `core` and `engine`; only the native
application (`apps/native`) depends on the renderers, nothing on `tools` or the application, and no
pure crate on wgpu or the browser: neither wgpu, naga, web-sys, js-sys nor wasm-bindgen but behind the features that
build their WebAssembly module (`module`, `js`), which `bun run lint` checks (`scripts/lint/dependency-rule.ts`). The TypeScript reaches the Rust only through the modules' generated bindings
(`src/wasm/`). What can be computed without a GPU belongs in a pure crate, where it is tested without a browser; a
domain computation the map and the data prepared for it share, in `crates/domain/geodesy`.

**The ports.** Explicit where the halves meet: the wasm-bindgen API, the `#[wasm_bindgen] impl Engine` blocks of
`legacy/crates/renderers/wgpu/src` and each format module's `module.rs` (`bindings/tiles3d`, `bindings/points`, `bindings/fields`,
and `legacy/crates/core` for the vector tiles module), typed in the generated declarations. Inside the engine:

- **its host**: what the engine asks of a browser or of a native app (the clock, the tasks, the warnings, the network,
  the decoded images) goes through `isard_engine::host`, one trait each, implemented by `host::web` and `host::native`
  ([the engine's host](#the-engine-s-host) below; [#500](https://github.com/IGNF/isard/issues/500), done): the rasters
  fetched by `legacy/crates/engine/src/raster/fetch.rs`, the same engine built for the web and natively;
- **its GPU**: the layers' draws in the renderer's lists (`isard_graphic_engine::renderer::draw`), their memory by
  handle through the GPU interface's port (`isard_rhi::memory`), drawn by wgpu and by Metal alike ([the host contract](./contribute/host-contract));
  some layers still keep their own wgpu pipelines behind the `Layer` trait (`legacy/crates/renderers/wgpu/src/layer.rs`), a
  part of the frame the scene places but does not describe yet ([#501](https://github.com/IGNF/isard/issues/501)).

Two ports are injected by the page. The 3D Tiles contents are loaded as tasks (`isard_system::Tasks`), given by
`setTiles3dTasks` (`render/layers/tiles3d/bindings.rs`): each task (`crates/domain/layers/src/city/tiles3d/task.rs`)
runs on the SDK's decoding workers through the 3D Tiles module (`bindings/tiles3d`), or on the page without them
(`src/decoding/page-decoder.ts`, which loads `decoder.page.js`, a file beside the workers, with the first content or
model), and comes back by `tiles3dArrived`. The point clouds' tasks go the same way (`setPointCloudTasks`, the point
cloud module's `runPointCloudTask`, back by `pointCloudArrived`). The raster tiles whose edges are read go through the
loader the page hands the engine, `setTileLoader`, which the engine knows as a `TileLoaderLike` (`decodeImage`,
`abort`; the SDK's implementation is the pool of decoding workers, `src/decoding/loader.ts`). Natively
the same tasks run on the application's threads, which fetch the contents through its host's network. Its other needs of its host
are behind ports of the same kind ([the engine's host](#the-engine-s-host)).

### Layers and trades

The code is cut two ways ([the rules, and why](./contribute/domain#the-rules)). **By layer** into crates, the
boundaries Cargo enforces: the core, pure; the scene and the engine, without a GPU; the renderers, the only code that
knows the GPU; the tools, the command line; and the SDK in TypeScript. **By trade** inside each layer, a folder per trade under the same English name in
every layer, so that a geodesist, a cartographer or someone who knows lidar finds their trade in one place:

```
                    geodesy  data  networks  relief  weather  lidar  city  cartography  imagery  defense  analysis
the SDK             packages/typescript/src/<trade>/ and test/<trade>/       + its base: map/, layers/, ui/, react/,
                                                                               bind/, workers/, style/, util/…
the scene           legacy/crates/scene/src/<trade>/                                + the frame, its graph, the ground
the renderers       legacy/crates/renderers/wgpu/src/render/<trade>/ (after #501)  + the passes, picking, the GPU's objects
the core (pure)     legacy/crates/core/src/<trade>/                                 + the view, the draw list
crates of a trade   geodesy (owned apart), lidar, weather (loaded apart: their own WebAssembly modules)
the tools           the command line isard
```

A trade may use another only as `scripts/lint/trades.json` declares, without cycles: cartography uses city (the extruded
buildings, the trees), city uses data (its features), every trade geodesy and the base. `bun run lint` checks it
(`scripts/lint/trades.ts`) with the table of the trades in [trades, and where their code lives](./contribute/domain#the-trades).

## The engines

The core is built from eleven crates: six pure (no GPU, no I/O, tested natively: `geodesy`, `core`, `scene`, `tiles3d`,
`lidar`, `weather`), the engine without a GPU (`engine`), two renderers (`renderers/wgpu`, `renderers/metal`) and their
shared test scenes (`renderers/scenes`), and the command line (`tools`). Crates follow the layers (the pure
computation, the scene and the map, the renderers, the command line);
within `legacy/crates/core`, each trade has a folder (`cartography/`, `relief/`, `city/`, `networks/`, `analysis/`, `imagery/`) beside
the base every trade uses. A trade has a crate of its own only when its WebAssembly module is loaded apart (`lidar`,
`weather`, `tiles3d`) or when another team owns it (`geodesy`): [where the domain code lives](./contribute/domain).

| Crate                            | What it does                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| -------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `crates/domain/geodesy`          | the domain computations: the bodies (Earth, Moon, Mars) and their ECEF and east-north-up frames, the French geoid (mainland and overseas), the built-in projections (Lambert-93, the CC zones, UTM, the overseas and polar grids) forward and inverse with their meridians' convergence and scale factor, attitudes turned to true north; the SDK's built-in CRSs as its module (built by `bindings/geodesy`); the geoid's grids described by a manifest read at build time; checked against PROJ (`tests/fixtures/crs.json`, `geoid.json`)                                                                                                                                                                                                     |
| `crates/domain/map`              | the map's state: the camera (`camera`: its `Pose`, the globe and flat views, framing, the tiles in view, the uniforms) and how it moves (`navigation`: the gestures, keys and wheel in `controls`, `easeTo` and `flyTo` in `flight`, the application's requests, the camera methods the SDKs are generated from), the ground the eye is kept above, the map's time (dates, steps, clock, sun) and its `map` module (the layers' order, the clock, the sun, the keys of a map's description); one implementation for the web, the native app and the Metal window                                                                                                                                                                                |
| `legacy/crates/core`             | the base: the selection of tiles in view and their loading state, the raster tiles' pool the ground's imagery, the relief and the draped layers share (`raster`), a frame's draw list and its passes (`draw`), polygons, lines and points made ready for the GPU (`mesh`), the styles; the trades, a folder each: `cartography` (the vector tiles made ready for the GPU, exported to the basemap workers as the vector tiles module, feature `module`; label placement; a raster in a projected CRS's own grid), `relief` (the altitudes cleaned and raised to the ellipsoid), `city` (extruded buildings and their roofs, models), `networks`, `analysis` (viewsheds, lines of sight, the clipping volume), `imagery` (panoramas, projectors) |
| `legacy/crates/engine`           | the engine without a GPU, which both renderers drive (#538): its host behind ports (`host`: the clock, the tasks, the warnings, the network, the decoded images; in a browser and natively), the map's layers in their order within its budgets (`map`, holding `isard_map::navigation`), the raster sources (`raster`), the 3D Tiles layers' loading, natively through the host's network (`tiles3d`), the labels' atlases and placement (`symbols`), the model layers held beside their model on the GPU (`models`), what the map measures by drawing (`probe`), the API a host hands the layers' data through (`api`)                                                                                                                        |
| `legacy/crates/renderers/wgpu`   | the renderer on wgpu, its engine exported to JavaScript and built natively too (its host the engine's, below): the scene's lists and the frame's graph encoded (`render::draw`, `engine/frame.rs`), the layers' page API (`render/`), what it still draws with its own pipelines (parts of the ground's and the backdrop's passes: the polar caps, the relief's depth round the viewsheds; the effects, viewsheds, panoramas and projectors, the page's custom layers, the immersive sessions), picking                                                                                                                                                                                                                                         |
| `legacy/crates/scene`            | the scene without a GPU (#529), being filled: the layers' state and what they prepare each frame, drawn by any backend from the core's draw lists; cut by trade as the core: the vector tiles (`cartography::vectors`), the circles, lines and fills (`data::*`), an application's WGSL layer (`custom`), the network (`networks::network`); at the base the frame (`backdrop`, `shadows`, `effects`, `graph`: the frame walked from its graph), the ground's draws and a raster source's tiles (`ground`, `raster`), the overlay, feature tables and fills over the relief they share                                                                                                                                                          |
| `legacy/crates/renderers/metal`  | the second renderer (#529), Metal without wgpu: the WGSL modules translated to MSL by naga, each material's pipelines made from its description; the scene's whole frame drawn from its lists (the ground, the vector tiles, the layers, 3D Tiles, point clouds, splats, picking, probes) and compared with wgpu's pictures of the same scenes; the native app's `--backend metal`                                                                                                                                                                                                                                                                                                                                                              |
| `legacy/crates/renderers/scenes` | the scenes both renderers' tests draw alike (their data, how two pictures are compared): a dev-dependency of the renderers, named `isard-test-scenes`, beside them since only they draw it                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| `apps/tools`                     | the command line `isard`, native: GeoJSON and GeoTIFF reprojected, altitudes to ellipsoidal heights and back, panorama attitudes to true north, the projections checked against PROJ; each crate played on its own (`inspect`, `tiles`, `draws`); built and run in the checks (`bun run test:tools`)                                                                                                                                                                                                                                                                                                                                                                                                                                            |

It ships as thirteen WebAssembly modules, each loaded only when needed (sizes near their budgets in `scripts/build/size.ts`, which `bun run lint` holds them to; `bun run build` prints today's):

| Module                           | Size (gzip) | Loaded                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| -------------------------------- | ----------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `isard_webgpu_bg.wasm`           | ~1079 KB    | by every map: the engine, 3D Tiles included                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| `isard_points_bg.wasm`           | ~84 KB      | in the decoding workers, with the first point cloud task: its downloads (range requests), the LAZ decoder (COPC, EPT), Potree's DEFAULT nodes                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| `isard_potree_bg.wasm`           | ~176 KB     | in the decoding workers, with the first BROTLI Potree node: the same with Brotli and its dictionary                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| `isard_tiles3d_bg.wasm`          | ~144 KB     | in the decoding workers, with the first tile of a 3D Tiles layer or a glTF model: its content's task run (downloaded, decoded: b3dm, glb, pnts, meshopt, SPZ; its images compressed), the engine then only uploading it                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| `isard_sog_bg.wasm`              | ~214 KB     | in the decoding workers, with the first SOG file of splats (`addSplats`): the 3D Tiles module with a lossless WebP decoder                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| `isard_draco_bg.wasm`            | ~104 KB     | in the decoding workers, with the first tile of Draco geometry: the Draco geometry alone, by `draco-core` (`bindings/draco`), the 3D Tiles module reading the tile with it; the native engine's decoder too                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| `isard_ktx2_bg.wasm`             | ~315 KB     | in the decoding workers, with the first KTX2 image: `basisu` (Basis Universal's transcoder ported, `bindings/ktx2`), the native engine's too                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| `isard_collada_bg.wasm`          | ~67 KB      | in the decoding workers, with the first COLLADA model (`addModels({ format: 'collada' })`): the document read by `quick-xml` and `isard-graphic-engine::formats::collada` (`bindings/collada`), the native engine's too                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| `isard_grid_bg.wasm`             | ~90 KB      | in the decoding workers, with the first GRIB2 or NetCDF file `map.readGrids` reads (its grids to the page) or the first square of `map.addStreetWind` (the potential flow round the buildings)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| `isard_geodesy_bg.wasm`          | ~45 KB      | with the package itself, embedded in it (base64) and compiled the first time a CRS needs it (a map without one never pays for it): the CRSs' projections and their names (`crates/domain/geodesy`, `geodesy/geodesy.api.ts` generated over it), reading no text; the basemap workers get the page's compiled module and the parameters of its proj4 definitions                                                                                                                                                                                                                                                                                                                         |
| `isard_vector_tiles_bg.wasm`     | ~247 KB     | in the basemap workers, with the first vector tile: the tiles downloaded (`isard_layers::xyz::download`, HTTP, through `isard-system`'s `Fetch` port), read (`isard_layers::vector_tiles::mvt`, the one MVT reader), and those of `vectors()` prepared for the engine in one call (`isard_layers::vector_tiles::prepare`: their features styled by the MapLibre style, cut to the tile, their fills triangulated and their lines in pieces), the main thread only uploading them; a basemap's labels made there too (`isard_layers::labels`: texts shaped, icons laid out, glyph ranges fetched); the trees, lamps and street furniture of a tile placed (`isard_layers::city::placed`) |
| `isard_archives_bg.wasm`         | ~134 KB     | in the page or a basemap worker, with the first `pmtiles://` or `mbtiles://` file: its tiles read in place by range requests and decompressed (`isard_layers::xyz::archive`: PMTiles directories, MBTiles on `graphic-engine`'s SQLite reader), out of the vector tiles module so that a vector map never loads them; the layer of an archive described from its header and its basic style too                                                                                                                                                                                                                                                                                         |
| `isard_geodesy_texts_bg.wasm`    | ~56 KB      | with the package itself, embedded in it (base64) and compiled at the first MGRS, `.prj` or proj4 call: UTM and MGRS, a `.prj`'s CRS, a proj4 definition's parameters (`crates/domain/geodesy`, through `bindings/geodesy-texts`)                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| `isard_imagery_bg.wasm`          | ~119 KB     | with the package itself, embedded in it (base64) and compiled at the first `parseKlv`, drone video or panoramas' walk: a video's KLV metadata read and its cameras, a calibrated panorama set's files read and turned to true north (the page converts the positions through the geodesy module), the walk from panorama to panorama (`crates/domain/layers`, `imagery`, through `bindings/imagery`), apart from the map module so that the first map does not compile them                                                                                                                                                                                                             |
| `isard_coordinate_grids_bg.wasm` | ~35 KB      | on the page, with the first `addMgrsGrid` or `addCrsGrid`: the grids' lines and labels for a view (`crates/domain/layers`, `coordinate_grids`, through `bindings/coordinate-grids`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |

The engine's network goes through its host: in a page it downloads the rasters and a 3D Tiles layer's tilesets
itself, and says what else it wants (the vector tiles' tasks, the 3D Tiles and point cloud requests the workers fetch), then
receives what arrives; natively it fetches the 3D Tiles' and the point clouds' files too, through the application's
`Network`. Its state is plain Rust (the raster cache, the 3D Tiles tree, styles, placement), in the crates without GPU
so that it can be tested without a browser. WebGPU reads nothing
back at once: picking, what is under a point and the GPU timings come a frame or two later.

### The engine's host

What the engine asks of its host goes through ports (`legacy/crates/engine/src/host.rs`, `isard-engine`), one trait each, implemented
by each host and chosen when the crate is built, so that calls go straight to it (nothing dynamic on a frame's paths
nor in the WebAssembly module):

| Port                                                                                            | In a browser (`host::web`)                                                                     | Natively (`host::native`)                                                                |
| ----------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------- |
| the clock and the tasks (`Host::now`, `sleep`, `spawn`)                                         | `performance.now()`, the page's timers, its microtasks                                         | `Instant`; the engine's tasks run when the application calls `run_tasks`                 |
| messages (`Host::warn`, `error`)                                                                | the console                                                                                    | the standard error                                                                       |
| a raster tile's request and its abort (`Host::fetch_encoded_image`, `fetch_heights`, `Aborts`)  | `fetch` with the page's rules (`setRequestHeaders`, `setAllowedOrigins`), an `AbortController` | the application's `Network`                                                              |
| the image decoder (`Host::decode_image`: `isard_system`'s `ImageDecode` port)                   | `createImageBitmap`, off the main thread; edges read by the decoding workers                   | `isard_system::native::images` (threads, `set_images`)                                   |
| the tiles an application draws (`DrawsTiles`, `DrawsCaps`: `addRaster`'s `loader` and `caps`)   | the page's functions returning promises                                                        | the application's `Tiles` and `Caps`                                                     |
| a decoded image copied into a texture (`DecodedImage::source`, `isard_rhi`'s `Gpu::copy_image`) | an `ImageBitmap` (`copyExternalImageToTexture`)                                                | RGBA pixels (`write_array`)                                                              |
| the surface (`gpu::Target`)                                                                     | the canvas                                                                                     | a window's surface, or a texture of its own read back (`Engine::headless`, `read_frame`) |

The 3D Tiles loader (`setTileLoader`, `TileLoaderLike`) is the page's port of the same kind, its tiles decoded in the
page's workers. The exports are the engine's methods: their `#[wasm_bindgen]` annotations are inert off WebAssembly,
where they are plain Rust; those taking or returning JavaScript values (objects, the page's images and videos, the
immersive sessions) are the web adapter's, built in WebAssembly only, over the engine's own (`take_pick` under
`pollPick`, `screen_point` under `project`). Natively the engine is built for Vulkan, Metal or DirectX 12 through
wgpu, and drawn on Metal without it by `isard-metal`; 3D Tiles, models, point clouds (COPC, EPT, Potree) and the
WGSL shader layers are built there, their files fetched through the host's network and decoded by the workers' code
(a point cloud's nodes on threads of their own, `host::native::off_thread`; a 3D tile's images by
`isard_system::native::images`). Still web-only: the immersive sessions (WebXR), the page's raw
WebGPU custom layers (on its own `GPUDevice`) and the page's images and videos (projectors, quads, panoramas fed from a
video or a canvas) ([#516](https://github.com/IGNF/isard/issues/516)). `legacy/crates/renderers/wgpu/tests/native.rs` draws
frames headless and compares them as the visual tests compare theirs (lavapipe's software Vulkan in the checks;
skipped without an adapter), and `legacy/crates/renderers/metal/tests/pictures.rs` draws the same scenes on Metal against
wgpu's pictures. `apps/native` opens a map in a window (`Engine::windowed`, or on Metal with `--backend metal`): its
`Network` a pool of threads making HTTPS requests with a cache on disk, its `Images` (`isard_system::native::images`) another decoding JPEG and PNG,
each answer waking the event loop, which runs the engine's tasks and asks for a frame; one frame at most per display
refresh, as a page's.

Every WGSL module is assembled in one place, the engine (`isard_graphic_engine::shaders`: a `Shader` each, one source
for every renderer, validated with naga without a GPU as WebGPU takes them and translated to MSL by its tests), made by
wgpu's renderer in one place (`render::shaders`) and translated by the Metal backend with naga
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
| `description-state.ts`            | what changes from one map description to the next (`setSpec`), found and applied on the page until the layers' and the scene's options are held in Rust |
| `overlay-host.ts`                 | markers, popups, panels and controls positioned over the canvas after each frame                                                                        |
| `hover-pick.ts`                   | what is under the pointer, read back a frame or two later without stalling the GPU                                                                      |
| `workers.ts`                      | the shared pools of workers                                                                                                                             |
| `events.ts`                       | the map's listeners and the events they hear                                                                                                            |
| `canvas.ts`                       | the canvas, its pixel ratio, the label canvas                                                                                                           |
| `workerpool.ts`                   | the basemap workers the vector tiles, the relief and the reprojected rasters share                                                                      |
| `layer-spec.ts`                   | `map.add({ type, … })`: a layer by its description                                                                                                      |
| `credits.ts`                      | the credits of the layers shown                                                                                                                         |
| `engine-settings.ts`, `checks.ts` | the options sent to an engine; the checks of a basemap and a network                                                                                    |

The map's parts that serve one trade are in its folder: the basemap's layers, a raster's source and the symbols'
glyphs and icons in `cartography/` (`basemap-layers.ts`, `raster.ts`, `glyphs.ts`, `icons.ts`; their atlases packed by
the renderer, `isard_graphic_engine::renderer::glyph_atlas`), what the panoramas need of
the map in `imagery/panorama-host.ts`, the viewsheds and the lines of sight in `analysis/`.

Each `add…` method returns a **layer handle** (a file per kind of layer in its trade's folder: `data/features.ts`,
`cartography/raster.ts`, `city/tiles3d.ts`…; `layers/layers.ts` their base): a thin object holding the layer's id in
the engine and sending it its data and style. The handles survive an engine change: after the GPU was lost (its WebGPU
device), the map creates a new engine and every handle recreates its layer in it.

A generated method that waits for the engine to reach a state (a 3D Tiles layer's `refine` and `bounds`: the tiles of
a box loaded) goes through `Layer.until` in the base: the engine is asked again every 100 ms until it answers. It is
wasm-facade's wait pattern, generated for any layer that declares one.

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

`isard/react` (`src/react/`) is a binding over the same handles: each component adds its layer or overlay when it
mounts, sends the least its props need when they change, and removes it when it unmounts. What a framework binding
needs to decide (which props a layer takes again, which ones make it anew, the order of the layers) is free of React in
`src/bind/`, so that another binding can reuse it.

Apps out of the page drive the map through messages. `isard-react-native` (`packages/react-native`) runs a small page
(`src/page.ts`) in a React Native app's WebView: the app sends the map's options, its layers as plain data (`map.add`'s
options with an id, an option read from the properties as `{ property }`, the values of a ramp) and its calls; the page
keeps the map's layers as the app's (added, their data or values set in place, built again, removed) and tells the
clicks and where the camera stops. The Python package `isard-map` (`packages/python`) runs the same page in a Jupyter
widget, its messages the widget's; isard itself comes from jsDelivr in both.

## The workers

Two workers keep the heavy work off the main thread:

- **`basemap.worker.js`** draws the vector basemaps: it fetches and decodes the vector tiles (MVT, PMTiles), draws
  their fills, lines and circles with the MapLibre style into images (Canvas 2D), or for `vectors()` cuts their fills,
  lines and buildings into geometry, styled per feature and made ready for the GPU by the vector tiles module,
  scatters the trees of their woods (`trees()`), and lists the labels for the page to shape and place. It also decodes
  the relief's PNG tiles, draws the rasters reprojected from other grids (Lambert-93) and reads a model's GRIB2 and
  NetCDF files into grids with the grid module (`map.readGrids`). Its entry answers the page's messages, each work run by its job (a
  table by type); each job lives in its trade's `worker/` folder (`src/cartography/worker/`: the labels and the
  images; `src/city/worker/`: the trees, lamps and furniture), what they
  share in the base's `src/decoding/basemap/` (their messages, the state they share, the geometry, the points along
  lines). On the page, `src/map/workerpool.ts` shares the workers
  among the vector tiles: a vector tile always goes to the same worker, which keeps it decoded.
- **`decoder.worker.js`** decodes 3D Tiles content with the 3D Tiles module (loaded by each worker with its first
  tile), Draco geometry and KTX2 textures with isard's Draco and KTX2 modules (loaded on first use), its opaque JPEG and PNG
  textures compressed for the GPU (BC1 or ETC1, `crates/technique/graphic-engine/src/formats/texture.rs`), and the point clouds' tasks
  with the point cloud module (`isard-layers::lidar::task`: heads, hierarchy pages, files, nodes). It transfers GPU-ready arrays back: the main thread only uploads them.

Their messages are typed in `src/decoding/basemap/protocol.ts` and `src/decoding/protocol.ts`; the request headers of
the page's request rules (`src/util/requests.ts`) are sent to them, and to the engine: the headers by URL prefix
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

**The SDK and the workers.** Typed messages: the requests and their answers in `src/decoding/basemap/protocol.ts` and
`src/decoding/protocol.ts`. Each request carries an id, its answer comes back with it, and the page keeps its promise
by that id (`src/decoding/loader.ts`, `src/map/workerpool.ts`). A request no longer wanted is aborted (an `abort`
message with its id: the worker stops its download). The answers' buffers and bitmaps are transferred, not copied:
the decoded vertices, indices and textures change thread without a copy, and the main thread only uploads them. The
engine's build is downloaded and compiled once per page (`src/engine-loader.ts`) and shared by every map of the page;
each worker loads the format module it needs (3D Tiles, point clouds, tessellation, grids) once, with its first piece
of work.

**The engine and the GPU.** Writes, then one submit a frame. Each frame writes its uniforms and the data that changed
(`queue.write_buffer`, `write_texture`), encodes its passes into one command encoder and submits it at the end
(`legacy/crates/renderers/wgpu/src/engine/frame.rs`); the custom layers split it in two, the page submitting its own work
between, and some uploads (a 3D Tiles tile's, a model's) submit an encoder of their own. On Metal, `isard-metal` does
the same with command buffers: the memory's copies committed first, then the frame's commands
(`crates/systems/rhi/src/metal/memory.rs`, `legacy/crates/renderers/metal/src/draw.rs`). Nothing is read back within the frame: a readback is copied into a
buffer, mapped asynchronously (`map_async`) and read a frame or two later, so the CPU never waits for the GPU.

**A 3D Tiles tile through all of them.**

1. The application adds the layer: `map.addTiles3d({ url })` makes a handle, which calls `engine.addTiles3d(url, …)`
   and keeps the id it returns. The map gave the engine where its contents' tasks run once, when it made it:
   `engine.setTiles3dTasks(host)` (`src/map/engines.ts`).
2. On a frame, the engine's streaming traverses the tree (`crates/technique/graphic-engine/src/streaming.rs`, over the
   tiles read by `crates/domain/layers/src/city/tiles3d/source.rs`, measured by `crates/domain/map/src/camera/volumes.rs`)
   and, for a tile it asks for, starts a task: its URL and placement (`Tiles3dTask`, `crates/domain/layers/src/city/tiles3d/task.rs`),
   handed to the page by `host.start(request, input)`.
3. The page posts a `tiles3d` message to its least busy decoding worker (`src/decoding/loader.ts`). The worker
   downloads the content and runs the task with the 3D Tiles module (`downloadTiles3dContent`, `runTiles3dTask`), its
   Draco geometry decoded by the Draco module, its images prepared for the GPU, and posts its words and images back,
   transferred. A tile that falls out of view while it loads is given up: the engine cancels its task, the worker
   aborts its download.
4. The page hands them to the engine (`engine.tiles3dArrived(request, words, images)`), which asks for a frame (`redraw`).
5. On the next frames the engine uploads the arrived tiles within the frame's budget (`legacy/crates/engine/src/tiles3d/load.rs`,
   raising them by the geoid if the layer's heights are altitudes), then draws them; `render()` returns true while
   tiles are still loading, and once none is, the map sends `idle`.

## A frame

```
 a move, a tile arrived, an animation ──► requestRender()
                                              │ (one frame per animation frame at most)
 frame-loop ──► Engine.render()
                 ├─ the flight stepped and the controls (keys, wheel, inertia) applied (isard_map::navigation);
                 │  camera settled on the relief; tiles in view selected (isard_core::view::tiles)
                 ├─ labels placed, the top layer first, in one collision grid (isard_graphic_engine::renderer::collisions)
                 ├─ the layers prepared (legacy/crates/scene): each its draw list in the core's types, its memory by handle;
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

**Labels.** The page shapes them (`src/cartography/glyphs.ts`, `icons.ts`): each label comes with its glyphs' quads, its
box and, for a text that follows its line's bends, the line around it. The engine places them
(`crates/domain/layers/src/labels/placement/on_screen.rs`): each anchor projected, its boxes (one per glyph for a curved
text) tested against the grid of 16-pixel cells shared by the symbol layers (`crates/technique/graphic-engine/src/renderer/collisions.rs`), what
fits taken. As MapLibre's, the collisions are worked out again every 300 ms while the camera moves and at once when it
stops; in between, each layer takes its boxes again and only lays out the labels it shows for the new camera (angles,
sizes, glyphs along their line), so a frame of motion costs about what the labels shown cost. A layer whose labels or
style change is placed at once. What a label shows fades in and out over 300 ms (its opacity in a texture the shader
reads), keeping its opacity when a tile brings it again.

## A tile

- **Rasters** (basemaps, WMTS, XYZ, the relief): the engine downloads the images itself and decodes them with the
  browser (`createImageBitmap`); the tiles drawn by code (a vector basemap, a reprojected grid, your `loader`) come
  from the page and its basemap worker.
- **Vector basemaps**: the page asks the basemap worker for the tiles in view; it returns images for the raster pool
  and label candidates, which the page shapes (glyphs) and the engine places. Drawn as geometry (`vectors()`), a tile
  comes back cut, styled per feature and made ready for the GPU (triangles, line pieces): the engine uploads it and
  draws the style's layers in order over every tile, each tile's fills over the relief held to the ground under it
  (the relief's lowest and highest blocks there), and restyles it without cutting it again. Past the source's deepest
  level, the tiles are cut again from its tiles down to level 18 (overzoom), each by the worker that keeps its source
  tile; a building cut at a tile's edge rises no wall there.
- **3D Tiles and point clouds**: the engine traverses its tree, then asks the tile loader (`src/decoding/loader.ts`)
  for the content it wants, by priority; a decoding worker fetches and decodes it; the engine uploads what comes back
  and drops what fell out of view (a budget of points; the map's GPU memory budget, shared by every layer's tiles,
  unloads the tiles drawn least recently past it).

### A vector tile, from the style to the pixel

A vector basemap drawn as geometry (`tiles.vectors()`), followed through the code as it is today. Paths in
`packages/typescript/src/` are written from there; the Rust ones from the root.

| #   | Step                                                                                                                                                                                                                                                                                                                                       | Where                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| --- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| 1   | The application asks for vector tiles; the map makes a `VectorTiles` and its workers                                                                                                                                                                                                                                                       | `map.ts:1682` (`vectorTiles`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| 2   | The style is fetched and its sources resolved (its TileJSON fetched) in Rust through the `Fetch` port, in one engine call; archived sources (PMTiles, MBTiles) read by the page                                                                                                                                                            | `cartography/vectortiles.ts:120`, `cartography/vectortiles/style.ts` (`loadVectorStyle`, `archiveTiles`), `legacy/crates/renderers/wgpu/src/render/layers/vectors/style.rs` (`loadVectorStyle`), `crates/domain/layers/src/maplibre_style/load.rs` (`load_style`)                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| 3   | The geometry layer is made: its style handed to the engine (`isard_layers::vector_tiles::layer`), which reads its style layers into rules whose values of the zoom are curves; the page's side of its tasks given to the engine, which broadcasts the style its tiles are cut under to every worker once (a version bumped by each change) | `cartography/vectortiles.ts:407` (`vectors`), `cartography/vectortiles/companions.ts` (`vectors`, `host`), `cartography/vectors.ts` (`setVectorStyle`, `setLoading`), `legacy/crates/renderers/wgpu/src/render/layers/vectors/bindings.rs` (`setVectorTileLayer`, `setVectorTileTasks`, `setVectorTileLoading`), `legacy/crates/engine/src/vector_tiles.rs` (`set_vector_tile_layer`), `crates/domain/layers/src/vector_tiles/layer.rs` (`VectorTileLayer`), `crates/domain/layers/src/vector_tiles/rules.rs` (`rules`, `is_street`), `crates/domain/layers/src/maplibre_style/rule.rs` (`rule`), `crates/technique/data/src/style/layer.rs` (`LayerRule`)                                                               |
| 4   | At each frame where the view or the tree changed, the engine traverses the tree of the source's tiles by error on screen: the tiles wanted, those drawn while others load, the requests to make or cancel, the tiles to let go                                                                                                             | `legacy/crates/renderers/wgpu/src/engine/frame.rs` (`stream_vector_tiles`), `legacy/crates/engine/src/vector_tiles.rs` (`VectorTileStream`), `crates/technique/graphic-engine/src/streaming.rs` (`Streaming::update`), `crates/technique/graphic-engine/src/spatial.rs` (`SpatialTree`), `crates/domain/layers/src/vector_tiles/source.rs` (`VectorTileSource`), the camera's measure of a tile `crates/domain/map/src/camera/tiles.rs` (`TileMeasure`, `StreamedTiles`)                                                                                                                                                                                                                                                 |
| 5   | After the draw, the engine starts a task per tile wanted (its input: the style's version, the tile, how it is cut), cancels those no longer wanted, lets go of the others, through the `Tasks` port; its affinity, the source tile                                                                                                         | `legacy/crates/engine/src/vector_tiles.rs` (`dispatch_vector_tile_tasks`: each layer's work, its nodes' keys, its source tiles held), `crates/domain/layers/src/vector_tiles/layer.rs` (`VectorTileTasks::dispatch`), `crates/domain/layers/src/vector_tiles/task.rs` (`VectorTileTask`), `crates/systems/system/src/ports/tasks.rs` (`Tasks`)                                                                                                                                                                                                                                                                                                                                                                           |
| 6   | The page's side of the tasks runs each on the worker that keeps its source tile                                                                                                                                                                                                                                                            | `cartography/vectortiles/companions.ts` (`host`, `run`), `cartography/vectortiles.ts` (`request`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| 7   | The worker runs its `vectors` job under the style broadcast to it (`vectorStyle`)                                                                                                                                                                                                                                                          | `workers/basemap.worker.ts` (`vectorTask`), `decoding/basemap/geometry.ts` (`setTaskStyle`, `tileVectors`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| 8   | The tile is downloaded once by the vector tiles module through the `Fetch` port (the worker's `fetch`, its timeouts and its retries in Rust) (a tile of a `pmtiles://` or `mbtiles://` file read by the archives module instead) and read (MVT) into columns, kept for the tiles that share it                                             | `decoding/basemap/tiles.ts` (`tile`: the cache shared by the worker's jobs), `bindings/vector-tiles/src/vector_tiles.rs` (`downloadVectorTile`), `crates/domain/layers/src/xyz/download.rs` (`download`), `crates/systems/system/src/web.rs` (`Browser`), `data/mvt.ts:130` (`decode`), `bindings/vector-tiles/src/vector_tiles.rs` (`readVectorTile`), `crates/domain/layers/src/vector_tiles/mvt.rs` (`decode`)                                                                                                                                                                                                                                                                                                        |
| 9   | In one call of the vector tiles module, its features are styled per feature (the style's expressions and filters compiled once and evaluated as MapLibre evaluates them), cut to the tile in the same order and made ready for the GPU (triangles, line pieces, blocks), copied out into one buffer handed over to the page                | `decoding/basemap/geometry.ts` (`tileVectors`, `compiledStyle`), `bindings/vector-tiles/src/vector_tiles.rs` (`runVectorTileTask`), `crates/domain/layers/src/vector_tiles/task.rs` (`run`: the same function the native threads run), `prepare.rs` (`prepare`), `styles.rs` (`style_tile`), `cut.rs` (`cut_tile`), `mesh.rs` (`tessellate`), `crates/domain/layers/src/maplibre_style/paint.rs` (`feature_style`), `crates/technique/graphic-engine/src/scene/` (clip, simplification, triangulation, pieces)                                                                                                                                                                                                           |
| 10  | Restyled (`setPaintProperty`, `setLayoutProperty`): the engine's layer says what the change asks (rules alone, its tiles' styles alone, a new cut), broadcasts the style's next version and starts a task of its styles alone per tile drawn or waiting (a tile in flight under the former version restyled once there)                    | `cartography/vectors.api.ts` (`setPaintProperty`, generated from `crates/domain/layers/src/vector_tiles/api.rs`), `legacy/crates/engine/src/vector_tiles.rs` (`VectorTileMap::set_vector_property`, `dispatch_vector_tile_tasks`), `crates/domain/layers/src/vector_tiles/layer.rs` (`VectorTileTasks::set_property`, `VectorTileTasks::arrived`, `Restyle`), `crates/domain/layers/src/vector_tiles/task.rs` (`run` with `restyle`), `crates/domain/layers/src/vector_tiles/packed.rs` (`pack_styles`)                                                                                                                                                                                                                  |
| 11  | Back on the page, the tile is handed to the engine in one call; step 4 of the next frame uploads it within the frame's budget and makes it its node's content, drawn by that frame                                                                                                                                                         | `cartography/vectors.ts` (`setTile`), `legacy/crates/renderers/wgpu/src/render/layers/vectors/bindings.rs` (`vectorTileArrived`), `crates/technique/graphic-engine/src/renderer/frame.rs` (`upload`, `FrameSource::upload_next`), `legacy/crates/engine/src/vector_tiles.rs` (`upload_next_vector_tile`), `legacy/crates/engine/src/api.rs` (`upload_vector_tile`), `crates/domain/layers/src/vector_tiles/packed.rs` (`Packed::ready`), `crates/technique/graphic-engine/src/renderer/tiles.rs` (`UploadedTile::upload`), `legacy/crates/scene/src/cartography/vectors/tile.rs` (`Tile::new`), its styles packed into the texels its shaders read: `crates/technique/graphic-engine/src/renderer.rs` (`feature_texels`) |
| 12  | Each frame, the layer evaluates its rules at the frame's zoom (`sublayer_at`), the graphic engine makes its draw list over the tiles in view and its sublayers' uniforms from the camera's values, and the backend encodes it with the vector shaders                                                                                      | `legacy/crates/renderers/wgpu/src/render/layers/vectors.rs:122` (`prepare`), `legacy/crates/scene/src/cartography/vectors.rs:288` (`prepare`), `crates/technique/graphic-engine/src/renderer/tiles.rs` (`list_draws`, `own_slots`, `TileFrame`), `crates/domain/layers/src/vector_tiles/style_layers.rs` (`ground_translation`, `pattern_origin`), `legacy/crates/renderers/wgpu/src/render/draw.rs:29` (`encode`), `crates/technique/graphic-engine/src/shaders/layers/vectors/fills.wgsl` and `lines.wgsl`                                                                                                                                                                                                             |

Two things a reader meets on this path:

- **Two files for the vector layer.** `cartography/vectortiles/companions.ts` is the function `vectors()`: it hands the
  style's layers to the engine and runs the tasks the engine starts on the workers. `cartography/vectors.ts` is the
  layer it returns, `VectorLayer`: the engine's layer of tiles, their uploads within a share of each frame, their
  sublayers and their styles.
- **One MVT reader, in the target's crates.** The workers, the native app and the LiDAR HD index read their vector
  tiles with `isard-layers::vector_tiles::mvt` (on the protobuf reader of `isard-graphic-engine::formats`), the first
  step of the `isard-layers::vector_tiles` slice; `data/mvt.ts` only shows its columns to the workers' jobs. The cut,
  the style and the rest of the path are still the former base's and the SDK's.

## Directions

Six changes of the architecture are decided, each in its issue: three done (#499, #500, #502), three being
implemented (#501, #529, #503). The rest of this page describes the code as it is today; each direction below says what
it is today, where it goes, and why.

- **Domain tools in one crate** ([#499](https://github.com/IGNF/isard/issues/499)), _done_. `crates/domain/geodesy`
  holds the domain computations (ellipsoids, geoids, projections forward and inverse on any ellipsoid, the meridians'
  convergence and the scale factor, the ECEF and east-north-up frames, attitudes to true north), moved out of
  `legacy/crates/core`: the engine runs them in the map, the SDK's built-in CRSs through its WebAssembly module (embedded in
  the package, compiled the first time a CRS needs it, its calls synchronous, the bulk paths one call for all their points), the
  native command line `apps/tools` before the map. The geoid's grids are described by a manifest read when the crate is
  built. _Why_: one source of truth per domain, kept by people who need not know the engine
  ([changing the geodesy](./contribute/geodesy)); the map and the data prepared for it give the same numbers, checked
  against PROJ (`isard proj-check`, [#497](https://github.com/IGNF/isard/issues/497)).
- **The engine's I/O behind ports** ([#500](https://github.com/IGNF/isard/issues/500)), _done_. What the engine asks
  of its host (the clock, the tasks, the warnings, the network, the decoded images) goes through
  `isard_engine::host`, the browser's and a native app's implementations behind it; `renderers/wgpu` built natively
  (wgpu's Vulkan, Metal, DirectX 12), the native scenes drawn headless in its tests, the native app (`apps/native`)
  its first native host. _Why_: the engine tested without a
  browser and usable from a native host, the web modules within their size budgets and their pictures unchanged.
- **Pushed data in one columnar model** ([#502](https://github.com/IGNF/isard/issues/502)), _done_. The lines,
  circles and fills keep their geometry in GeoArrow's layout (`src/data/columns.ts`): f64 Mercator positions, the
  heights apart, offsets per level; a GeoArrow table kept so in columns (`FeatureColumns`, its attributes typed
  columns, `src/data/geoarrow.ts`), GeoJSON kept as given and its geometry made in the same layout when needed. Each
  consumer derives its own form: the engine's arrays and GPU buffers, the styles and filters, picking, the export
  ([feature layers in columns](#feature-layers-in-columns)); the vector tiles and 3D Tiles keep their direct path.
  _Why_: one representation of the data for drawing it, exporting it and analysing it.
- **A frame's draw list from the pure core** ([#501](https://github.com/IGNF/isard/issues/501)). _Today_: most layers
  live in `legacy/crates/scene`, their `prepare` making a draw list in the core's types (`isard_core::draw`: a draw per batch,
  or per tile, in view, its material, its mesh and bindings by handle, its ranges of indices, the passes it takes part
  in), which each backend encodes (`render::draw` on wgpu: the material's pipelines, the handles resolved by the
  layer), at no cost measured. What a layer keeps on the GPU goes through a port of the core
  (`isard_rhi::memory`): buffers, tables and images made and written from the bytes the layer already has, held
  by owned handles that go back to the backend when dropped (freed at the next frame, once no list names them), the
  groups binding them made and kept by the backend (`render::draw::memory`). The frame's passes, what each reads and
  writes, are described in `isard_graphic_engine::renderer::graph` (`FRAME`) and walked by the scene (`isard_graphic_engine::renderer::frame::walk`)
  into the nodes each backend encodes in order. What the scene does not describe yet stays wgpu's, with its own
  pipelines, at its place in the graph: parts of the ground's and the backdrop's passes, the effects, the viewsheds,
  the panoramas and projectors, the immersive sessions, the page's custom layers.
  _Target_: those parts described by the scene too, every pass of `render/passes` a node of the graph; the
  specialised materials kept. _Why_: what a frame draws tested without a GPU, the renderer one backend of it, at no
  cost per frame (`bun run perf` unchanged against `main`).
- **A second renderer** ([#529](https://github.com/IGNF/isard/issues/529)), on #501. _Today_: `isard-metal` (Metal
  without wgpu, the same WGSL translated to MSL by naga) draws the scene's lists and walks the same graph; the native
  scenes are compared image by image with wgpu's (`legacy/crates/renderers/metal/tests/pictures.rs`), and the native app
  draws the whole map on it (`--backend metal`: the ground, the buildings, the sun and the night, the labels, 3D
  Tiles). _Target_: every part of the frame on it, none left to wgpu's own pipelines (#501). _Why_: the proof that
  replacing the renderer in ten years means writing one backend, and a check now that nothing of wgpu leaks into the
  scene. Native backends for Linux (Vulkan) and Windows (DirectX 12) follow the same way, so what the backends share
  stays in the core and names no API: the lists, the memory port, the WGSL (naga writes MSL, SPIR-V and HLSL alike),
  the view's uniforms.
- **Virtual texturing** ([#503](https://github.com/IGNF/isard/issues/503)). _Today_: a texture array per raster source,
  least recently used first (`render/layers/raster.rs`), page tables (`crates/technique/graphic-engine/src/renderer/pages.rs`,
  `render/shared/overlay.rs`), a stack of up to four sources (`raster::STACK`) in one instanced call (`crates/technique/graphic-engine/src/renderer/ground.rs`, uploaded and
  drawn again under the ground layers by `render/layers/raster/pass.rs`); the
  3D Tiles drawn with their own textures, a draw per tile. _Target_: one cache of pages shared by the rasters and the
  3D Tiles' textures, its loads driven by a low-resolution feedback pass read back as picking is, the 3D Tiles sharing
  a pipeline drawn together. _Why_: fewer draws, and loads that follow what the screen samples, within WebGPU's limits
  (256 layers per texture array guaranteed).

## Building and packaging

`bun run build` (`scripts/build/build.ts`) compiles the crates to their modules, generates their bindings
(wasm-bindgen), optimises them (wasm-opt), compiles the package's TypeScript, bundles the two workers on their own, and
checks the gzipped sizes against their budgets (`scripts/build/size.ts`): a build over budget fails. The npm package
ships the modules, the workers and the ES modules side by side; `engine-loader.ts` finds them next to itself, at the
`assetsUrl` given, or where the [Vite plugin](./guide/getting-started#with-a-bundler) copied them.

The [develop guide](./guide/develop) has the commands, the tests (Rust natively, TypeScript with `bun test`, the examples
in a headless browser against recorded data) and the release.
