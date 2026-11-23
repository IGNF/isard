---
aside: false
pageClass: wide-page
---

# Architecture

<ArchitectureDiagram />

Isard is a map engine in two halves: a **Rust core compiled to WebAssembly**, which owns the GPU (WebGPU through
wgpu, or its WebGL2 fallback), the camera
and every layer's state, and a **TypeScript SDK**, which owns the page (the canvas, events, overlays, workers,
network) and hands the core what it needs. This page names the pattern, follows the pieces from the outside in, says
how they talk, then follows a frame and a tile through them. The [layout of the repository](./guide/develop#layout)
lists the folders; [trades, and where their code lives](./contribute/domain) states the rules the code is cut by
and says, subject by subject (geodesy, projections, labels…), which files compute, draw and expose it.

## The pattern

A **functional core in an imperative shell**, close to a hexagonal architecture (ports and adapters):

- **The core, pure**: `crates/geodesy`, `crates/core`, `crates/tiles3d`, `crates/lidar` and `crates/weather`. No
  GPU, no browser, no I/O: given a camera, the tiles that arrived and the page's arrays, they compute what is in view,
  what to load, where the labels go and the geometry the GPU gets; `crates/geodesy` holds the domain computations
  they place things by (the bodies' ellipsoids, the geoid, the projections, the meridians' convergence). Tested
  natively (`cargo test`).
- **The engine without a GPU**: `crates/scene` and `crates/engine`. The layers' draw lists, the frame's graph and its
  walk (`crates/scene`); the map itself (`crates/engine`): its camera and how it moves, its layers and their loading
  within its budgets, the frame prepared in its order, the API a host feeds it with (vector tiles, styles, labels).
  What it asks of a GPU goes through a port (`isard_core::draw::gpu`: buffers, images, read back) any renderer
  implements.
- **The GPU's adapters**: `crates/renderers/wgpu` (the browser's WebGPU and WebGL2, and Vulkan, DirectX 12 or Metal
  natively) and `crates/renderers/metal` (Metal without wgpu). Each turns the draw lists and the frame's graph into its
  API's buffers, textures, pipelines and passes, from the same WGSL; they alone hold GPU objects, and draw the same
  frame (the native scenes compared image by image).
- **The browser's and the developer's side**: `packages/typescript`. The API an application calls, the canvas and its
  events, the network, the workers, the formats read.
- **A machine's side**: `crates/tools`, the native command line `isard`. Files read and written around
  `crates/geodesy`: data prepared before the map by the computations the map runs
  ([data prepared before the map](./guide/prepare)).
- **A native window's side**: `apps/native`, the application `isard-native`. The engine driven without a browser
  through its native host's ports (below): a window and its gestures (winit), the requests and the image decoding on
  threads of its own, OpenFreeMap's tiles read and cut there with the core's code (`isard_core::data::mvt`,
  `cartography::vector_tiles`), as the page's workers do theirs. Drawn through wgpu or on Metal without it
  (`--backend metal`), and on iOS on Metal (`bun run native:ios`) ([its README](https://github.com/IGNF/isard/tree/main/apps/native)).

**The dependency rule**: dependencies point inwards. `crates/geodesy` depends on none of the others, and the others
on it for the domain (`core`, `scene`, `tiles3d`, `lidar`, `renderers/wgpu`, `tools`); `renderers/wgpu` depends on the pure
crates, `tiles3d`, `lidar` and `weather` on `core`; `scene` on `core`, `geodesy`, `weather` (the flows), `tiles3d` (the models and the 3D Tiles' meshes) and `lidar` (the point clouds' style and points), and `renderers/metal` on `scene`; only the native application (`apps/native`) depends on
`renderers/wgpu`, nothing on `tools` or the application, and no
pure crate on wgpu or the browser: neither wgpu, naga, web-sys, js-sys nor wasm-bindgen but behind the features that
build their WebAssembly module (`module`, `js`), which `bun run lint` checks (`scripts/lint/dependency-rule.ts`). The TypeScript reaches the Rust only through the modules' generated bindings
(`src/wasm/`). What can be computed without a GPU belongs in a pure crate, where it is tested without a browser; a
domain computation the map and the data prepared for it share, in `crates/geodesy`.

**The ports.** Explicit where the halves meet: the wasm-bindgen API, the `#[wasm_bindgen] impl Engine` blocks of
`crates/renderers/wgpu/src` and each format module's `module.rs` (`crates/tiles3d`, `crates/lidar`, `crates/weather`,
and `crates/core` for the tessellation module), typed in the generated declarations. Inside the engine:

- **its host**: what the engine asks of a browser or of a native app (the clock, the tasks, the warnings, the network,
  the decoded images) goes through `isard_engine::host`, one trait each, implemented by `host::web` and `host::native`
  ([the engine's host](#the-engine-s-host) below; [#500](https://github.com/IGNF/isard/issues/500), done): the rasters
  fetched by `crates/engine/src/raster/fetch.rs`, the same engine built for the web and natively;
- **its GPU**: the layers' draws in the core's lists, their memory by handle through the core's port
  (`isard_core::draw::gpu`), drawn by wgpu and by Metal alike ([the host contract](./contribute/host-contract));
  some layers still keep their own wgpu pipelines behind the `Layer` trait (`crates/renderers/wgpu/src/layer.rs`), a
  part of the frame the scene places but does not describe yet ([#501](https://github.com/IGNF/isard/issues/501)).

One port is injected: the 3D Tiles and point cloud loader the page hands the engine, `setTileLoader`
(`render/layers/tiles3d/bindings.rs`). The engine knows it as a `TileLoaderLike` (`crates/tiles3d/src/module.rs`:
`load(…) → Promise`, `abort(id)`, `loadPoints`, `sortSplats`…); the SDK's implementation is a pool of decoding workers
(`src/decoding/loader.ts`); without one, the engine decodes the tiles on the main thread. The
[directions](#directions) below put the engine's other needs of its host behind ports of the same kind.

### Layers and trades

The code is cut two ways ([the rules, and why](./contribute/domain#the-rules)). **By layer** into crates, the
boundaries Cargo enforces: the core, pure; the renderer, the only code that knows the GPU; the tools, the command
line; and the SDK in TypeScript. **By trade** inside each layer, a folder per trade under the same English name in
every layer, so that a geodesist, a cartographer or someone who knows lidar finds their trade in one place:

```
                    geodesy  data  networks  relief  weather  lidar  city  cartography  imagery  defense  analysis
the SDK             packages/typescript/src/<trade>/ and test/<trade>/       + its base: map/, layers/, ui/, react/,
                                                                               bind/, workers/, style/, util/…
the scene          crates/scene/src/<trade>/                                + the frame, its graph, the ground
the renderer        crates/renderers/wgpu/src/render/<trade>/ (after #501)      + the passes, picking, the host's ports
the core (pure)     crates/core/src/<trade>/                                 + the view, the draw list
crates of a trade   geodesy (owned apart), lidar, weather, tiles3d (loaded apart: their own WebAssembly modules)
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
within `crates/core`, each trade has a folder (`cartography/`, `relief/`, `city/`, `networks/`, `analysis/`, `imagery/`) beside
the base every trade uses. A trade has a crate of its own only when its WebAssembly module is loaded apart (`lidar`,
`weather`, `tiles3d`) or when another team owns it (`geodesy`): [where the domain code lives](./contribute/domain).

| Crate                    | What it does                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| ------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `crates/geodesy`         | the domain computations: the bodies (Earth, Moon, Mars) and their ECEF and east-north-up frames, the French geoid (mainland and overseas), the built-in projections (Lambert-93, the CC zones, UTM, the overseas and polar grids) forward and inverse with their meridians' convergence and scale factor, attitudes turned to true north; the SDK's built-in CRSs as its module (feature `module`); the geoid's grids described by a manifest read at build time; checked against PROJ (`tests/fixtures/crs.json`, `geoid.json`)                                                                                                                                                                                                                                                                                        |
| `crates/core`            | the base: the camera and its views (globe, Mercator, the flat views of a projected CRS, first person), the selection of tiles in view and their loading state, the raster tiles' pool the ground's imagery, the relief and the draped layers share (`raster`), a frame's draw list and its passes (`draw`), polygons, lines and points made ready for the GPU (`mesh`), the styles; the trades, a folder each: `cartography` (the vector tiles made ready for the GPU, exported to the basemap workers as the tessellation module, feature `module`; label placement; a raster in a projected CRS's own grid), `relief` (the altitudes cleaned and raised to the ellipsoid), `city` (extruded buildings and their roofs, models), `networks`, `analysis` (viewsheds, lines of sight, the clipping volume), `imagery` (panoramas, projectors) |
| `crates/tiles3d`         | the 3D Tiles tree and its traversal (refinement, implicit tiling), the decoding of b3dm, pnts and glb (meshopt, quantization, metadata)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| `crates/lidar`           | point clouds (COPC, EPT, Potree): the LAS header, the octree hierarchy, its traversal; the LAZ decoder built apart                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| `crates/engine`          | the engine without a GPU, which both renderers drive (#538), being filled: for now its host behind ports (the clock, the tasks, the warnings, the network, the decoded images; in a browser and natively), the renderer copying an image into its textures its own way                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| `crates/renderers/wgpu`  | the engine on wgpu, exported to JavaScript and built natively too (its host behind ports, below): the ground (rasters over the relief), the layers (`render/`, their shaders in WGSL), the passes (shadows and night, viewsheds, panoramas, custom layers), picking                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| `crates/scene`           | the scene without a GPU (#529), being filled: the layers' state and what they prepare each frame, drawn by any backend from the core's draw lists; cut by trade as the core: the extrusions, models, 3D Tiles and volumes (`city::extrusions`, `city::models` and `city::tiles3d` over `city::meshes`, `city::volumes`), the vector tiles and labels (`cartography::vectors`, `cartography::symbols`), the circles, lines and fills (`data::*`), the network (`networks::network`), the flows (`weather::flow`), the point clouds' points (`lidar::points`); at the base the frame (`backdrop`, `shadows`, `effects`, `graph`: the frame walked from its graph), the ground's draws and a raster source's tiles (`ground`, `raster`), the overlay, feature tables and fills over the relief they share                                                              |
| `crates/renderers/metal` | the second renderer (#529), Metal without wgpu: the WGSL modules translated to MSL by naga, each material's pipelines made from its description; the scene's whole frame drawn from its lists (the ground, the vector tiles, the layers, 3D Tiles, point clouds, splats, picking, probes) and compared with wgpu's pictures of the same scenes; the native app's `--backend metal` |
| `crates/renderers/scenes` | the scenes both renderers' tests draw alike (their data, how two pictures are compared): a dev-dependency of the renderers, named `isard-test-scenes`, beside them since only they draw it |
| `crates/weather`         | GRIB2 and classic NetCDF files read into grids of longitudes and latitudes (a model's wind), the wind through a city's streets, the flow layers' particles                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| `crates/tools`           | the command line `isard`, native: GeoJSON and GeoTIFF reprojected, altitudes to ellipsoidal heights and back, panorama attitudes to true north, the projections checked against PROJ; each crate played on its own (`inspect`, `tiles`, `draws`); built and run in the checks (`bun run test:tools`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |

It ships as eleven WebAssembly modules, each loaded only when needed (sizes near their budgets in `scripts/build/size.ts`, which `bun run lint` holds them to; `bun run build` prints today's):

| Module                  | Size (gzip) | Loaded                                                                                                                                                                                                                                                                            |
| ----------------------- | ----------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `isard_webgpu_bg.wasm`  | ~827 KB     | by every map where the browser has WebGPU: the engine, 3D Tiles included                                                                                                                                                                                                          |
| `isard_webgl2_bg.wasm`  | ~1705 KB    | instead, where the browser has no WebGPU: the same engine on wgpu's WebGL2 backend (shaders translated to GLSL by naga)                                                                                                                                                           |
| `isard_points_bg.wasm`  | ~68 KB      | in the decoding workers, with the first point cloud node: the LAZ decoder (COPC, EPT), Potree's DEFAULT nodes                                                                                                                                                                     |
| `isard_potree_bg.wasm`  | ~155 KB     | in the decoding workers, with the first BROTLI Potree node: the same with Brotli and its dictionary                                                                                                                                                                               |
| `isard_tiles3d_bg.wasm` | ~99 KB      | in the decoding workers, with the first tile of a 3D Tiles layer or a model: its content decoded for the GPU (b3dm, glb, pnts, meshopt), the engine then only uploading it                                                                                                        |
| `isard_sog_bg.wasm`     | ~164 KB     | in the decoding workers, with the first SOG file of splats (`addSplats`): the 3D Tiles module with a lossless WebP decoder                                                                                                                                                        |
| `isard_draco_bg.wasm`   | ~190 KB     | in the decoding workers, with the first tile of Draco geometry: the 3D Tiles module with `draco-core`, the native engine's decoder too                                                                                                                                            |
| `isard_basis_bg.wasm`   | ~412 KB     | in the decoding workers, with the first KTX2 image: the 3D Tiles module with `basisu` (Basis Universal's transcoder ported), the native engine's too                                                                                                                              |
| `isard_grid_bg.wasm`    | ~70 KB      | in the basemap workers, with the first GRIB2 or NetCDF file `map.readGrids` reads (its grids to the page) or the first `vectorTiles().streetWind` (the potential flow round the buildings)                                                                                        |
| `isard_geodesy_bg.wasm` | ~31 KB      | with the package itself, embedded in it (base64) and compiled the first time a CRS needs it (a map without one never pays for it): the projections of the built-in CRSs (`crates/geodesy`, `geodesy/crs.ts` a facade over it); the basemap workers get the page's compiled module |
| `isard_tess_bg.wasm`    | ~51 KB      | in the basemap workers, with the first vector tile drawn as geometry (`vectors()`): its fills triangulated and its lines cut there, the code the engine would run on the main thread (`isard_core::cartography::vector_tiles`), which then only uploads them                      |

The engine holds no network code of its own beyond the raster downloads: it says what it wants (`wantedTiles`, the
3D Tiles and point cloud requests) and receives what arrives. Its state is plain Rust (the raster cache, the 3D Tiles
tree, styles, placement), in the crates without GPU so that it can be tested without a browser. WebGPU reads nothing
back at once: picking, what is under a point and the GPU timings come a frame or two later.

### The engine's host

What the engine asks of its host goes through ports (`crates/engine/src/host.rs`, `isard-engine`), one trait each, implemented
by each host and chosen when the crate is built, so that calls go straight to it (nothing dynamic on a frame's paths
nor in the WebAssembly module):

| Port                                                                                          | In a browser (`host::web`)                                                                     | Natively (`host::native`)                                                                |
| --------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------- |
| the clock and the tasks (`Host::now`, `sleep`, `spawn`)                                       | `performance.now()`, the page's timers, its microtasks                                         | `Instant`; the engine's tasks run when the application calls `run_tasks`                 |
| messages (`Host::warn`, `error`)                                                              | the console                                                                                    | the standard error                                                                       |
| a raster tile's request and its abort (`Host::fetch_image`, `fetch_heights`, `Aborts`)        | `fetch` with the page's rules (`setRequestHeaders`, `setAllowedOrigins`), an `AbortController` | the application's `Network`                                                              |
| the image decoder                                                                             | `createImageBitmap`, off the main thread                                                       | the application's `Decoder`                                                              |
| the tiles an application draws (`DrawsTiles`, `DrawsCaps`: `addRaster`'s `loader` and `caps`) | the page's functions returning promises                                                        | the application's `Tiles` and `Caps`                                                     |
| a decoded image copied into a texture (`DecodedImage`)                                        | an `ImageBitmap` (`copyExternalImageToTexture`)                                                | RGBA pixels (`write_texture`)                                                            |
| the surface (`gpu::Target`)                                                                   | the canvas                                                                                     | a window's surface, or a texture of its own read back (`Engine::headless`, `read_frame`) |

The 3D Tiles loader (`setTileLoader`, `TileLoaderLike`) is the page's port of the same kind, its tiles decoded in the
page's workers. The exports are the engine's methods: their `#[wasm_bindgen]` annotations are inert off WebAssembly,
where they are plain Rust; those taking or returning JavaScript values (objects, the page's images and videos, the
immersive sessions) are the web adapter's, built in WebAssembly only, over the engine's own (`take_pick` under
`pollPick`, `screen_point` under `project`). Natively the engine is built for Vulkan, Metal or DirectX 12; the layers
loaded by the page's workers (3D Tiles, models, point clouds), the custom layers and the immersive sessions are not
built there yet. `crates/renderers/wgpu/tests/native.rs` draws a frame headless and compares it as the visual tests
compare theirs (lavapipe's software Vulkan in the checks; skipped without an adapter). `apps/native` opens a map in a
window (`Engine::windowed`): its `Network` a pool of threads making HTTPS requests with a cache on disk, its
`Decoder` another decoding JPEG and PNG, each answer waking the event loop, which runs the engine's tasks and asks
for a frame; one frame at most per display refresh, as a page's.

Every WGSL module is assembled in one place, the core (`isard_core::draw::shaders`: a `Shader` each, one source for
every renderer), and made by the engine in one place (`render::shaders`), whose tests validate them with naga without
a GPU, as WebGPU takes them and translated to GLSL ES 3.0 as the WebGL2 fallback does. The view's uniforms are the
core's too (`draw::view`).

## The SDK

`packages/typescript` is the npm package. `GeoMap` (`src/map.ts`) is what an application holds; its parts live in
`src/map/`:

| Part                              | Role                                                                                               |
| --------------------------------- | -------------------------------------------------------------------------------------------------- |
| `engines.ts`                      | the engine class (WebGPU, or its WebGL2 fallback), made asynchronously, and the decoding workers   |
| `layer-stack.ts`                  | the drawing order of the layers, mirrored into the engine                                          |
| `frame-loop.ts`                   | frames on demand: a frame is drawn only when something asked for it (a move, a tile, an animation) |
| `overlay-host.ts`                 | markers, popups, panels and controls positioned over the canvas after each frame                   |
| `hover-pick.ts`                   | what is under the pointer, read back a frame or two later without stalling the GPU                 |
| `workers.ts`                      | the shared pools of workers                                                                        |
| `events.ts`                       | the map's listeners and the events they hear                                                       |
| `canvas.ts`                       | the canvas, its pixel ratio, the label canvas, a lost WebGL context watched                        |
| `workerpool.ts`                   | the basemap workers the vector tiles, the relief and the reprojected rasters share                 |
| `layer-spec.ts`                   | `map.add({ type, … })`: a layer by its description                                                 |
| `credits.ts`                      | the credits of the layers shown                                                                    |
| `engine-settings.ts`, `checks.ts` | the options sent to an engine; the checks of a basemap and a network                               |

The map's parts that serve one trade are in its folder: the basemap's layers, a raster's source and the symbols'
atlases in `cartography/` (`basemap-layers.ts`, `raster-source.ts`, `symbol-atlases.ts`), what the panoramas need of
the map in `imagery/panorama-host.ts`, the viewsheds and the lines of sight in `analysis/`.

Each `add…` method returns a **layer handle** (a file per kind of layer in its trade's folder: `data/features.ts`,
`cartography/raster.ts`, `city/tiles3d.ts`…; `layers/layers.ts` their base): a thin object holding the layer's id in
the engine and sending it its data and style. The handles survive an engine change: after the GPU was lost (its device, or the
fallback's WebGL context), the map creates a new engine and every handle recreates its layer in it.

### Feature layers in columns

Between what the application gives and what the engine draws, the lines, circles and fills use one layout of their
geometry (`src/data/columns.ts`, #502), GeoArrow's: one of three kinds, its multipoint, multilinestring and
multipolygon, the positions in Mercator as 64-bit floats, interleaved (precise to the millimetre anywhere, where the
GPU's 32 bits relative to an origin are made by the engine), the heights apart, and per level an array of offsets into
the next (a feature's polygons, a polygon's rings, a ring's positions).

A GeoArrow table is kept so, in columns (`FeatureColumns`): its geometry read once from its buffers into Mercator, its
attributes typed columns (`src/data/geoarrow.ts`, without apache-arrow); all typed arrays, it can go to a worker as it
is. GeoJSON is kept as the application gave it (`GeoJsonRows`), its geometry made in the same layout when the engine
needs it, then dropped: the features hold it already, a layer keeps no more than they.

Each consumer makes its own form from either: the engine its arrays (a feature per part, from the outermost offsets)
and, from them, its GPU buffers relative to an origin and its style texels (`crates/core/src/style.rs`); the styles,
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
  lines and buildings into geometry, styled per feature and made ready for the GPU by the tessellation module,
  scatters the trees of their woods (`trees()`), and lists the labels for the page to shape and place. It also decodes
  the relief's PNG tiles, draws the rasters reprojected from other grids (Lambert-93) and reads a model's GRIB2 and
  NetCDF files into grids with the grid module (`map.readGrids`), and computes the wind through a city's streets round
  the buildings of its tiles (`streetWind`). Its entry answers the page's messages, each work run by its job (a
  table by type); each job lives in its trade's `worker/` folder (`src/cartography/worker/`: the labels and the
  images; `src/city/worker/`: the trees, lamps and furniture; `src/weather/worker/`: the streets' wind), what they
  share in the base's `src/decoding/basemap/` (their messages, the state they share, the geometry, the points along
  lines). On the page, `src/map/workerpool.ts` shares the workers
  among the vector tiles: a vector tile always goes to the same worker, which keeps it decoded.
- **`decoder.worker.js`** decodes 3D Tiles content with the 3D Tiles module (loaded by each worker with its first
  tile), Draco geometry and KTX2 textures with isard's Draco and KTX2 modules (loaded on first use), its opaque JPEG and PNG
  textures compressed for the GPU (BC1 or ETC1, `crates/tiles3d/src/texture.rs`), and the COPC chunks of point
  clouds with the point cloud module. It transfers GPU-ready arrays back: the main thread only uploads them.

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
than objects, such as `wantedTiles(id)`, three `u32` per tile (z, x, y), the nearest first. `render()` draws the frame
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
(`engine/frame.rs`); the custom layers split it in two, the page submitting its own work between, and some uploads (a
3D Tiles tile's, a model's) submit an encoder of their own. Nothing is read back within the frame: a readback is copied
into a buffer, mapped asynchronously (`map_async`) and read a frame or two later, so the CPU never waits for the GPU.

**A 3D Tiles tile through all of them.**

1. The application adds the layer: `map.addTiles3d({ url })` makes a handle, which calls `engine.addTiles3d(url, …)`
   and keeps the id it returns. The map gave the engine its loader once, when it made it: `engine.setTileLoader(loader)`
   (`src/map/engines.ts`).
2. On a frame, the engine traverses the tree (`crates/tiles3d/src/tileset/traversal.rs`) and, for a tile it wants,
   calls the loader: `loader.load(id, url, transform, …)`, a promise (`crates/engine/src/tiles3d/fetch.rs`).
3. The loader posts a `load` message to its least busy decoding worker and keeps the promise by the id. The worker
   fetches the content, decodes it with the 3D Tiles module and posts the decoded tile back, its buffers transferred.
   A tile that falls out of view while it loads is given up: the engine calls `loader.abort(id)`, the worker aborts its
   download.
4. The promise resolves; the engine queues the tile and asks for a frame (`redraw`).
5. On the next frames the engine uploads the queued tiles within the frame's budget (`crates/engine/src/tiles3d/load.rs`,
   raising them by the geoid if the layer's heights are altitudes), then draws them; `render()` returns true while
   tiles are still loading, and once none is, the map sends `idle`.

## A frame

```
 a move, a tile arrived, an animation ──► requestRender()
                                              │ (one frame per animation frame at most)
 frame-loop ──► Engine.render()
                 ├─ camera settled on the relief; tiles in view selected (isard_core::view::tiles)
                 ├─ labels placed, the top layer first, in one collision grid (isard_core::cartography::symbols::collision)
                 ├─ ground: rasters draped over the relief, the globe or the plane, the sky and atmosphere
                 ├─ layers in their order: features, extrusions, networks, vector tiles, flows, 3D Tiles, models, point clouds, custom
                 ├─ the sun's shadows (a depth map from the sun); at night, its blue, then the lights (windows, streets)
                 ├─ effects: viewsheds (a depth cube per observer), swipe
                 └─ labels drawn last
            ◄── the tiles to request, whether it is still loading
 frame-loop ──► overlays positioned, 'render' / 'move' / 'idle' events
```

Nothing is drawn while nothing changes: the map is idle once every tile in view has arrived and no animation runs
(`idle` event, `layer.ready`).

**Labels.** The page shapes them (`src/cartography/glyphs.ts`, `icons.ts`): each label comes with its glyphs' quads, its
box and, for a text that follows its line's bends, the line around it. The engine places them
(`crates/core/src/cartography/symbols/placement.rs`): each anchor projected, its boxes (one per glyph for a curved
text) tested against the grid of 16-pixel cells shared by the symbol layers (`crates/core/src/cartography/symbols/collision.rs`), what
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

## Directions

Six changes of the architecture are decided, each in its issue: two done (#499, #500), four being implemented. The rest of this
page describes the code as it is today; each direction below says what it is today, where it goes, and why.

- **Domain tools in one crate** ([#499](https://github.com/IGNF/isard/issues/499)), _done_. `crates/geodesy`
  holds the domain computations (ellipsoids, geoids, projections forward and inverse on any ellipsoid, the meridians'
  convergence and the scale factor, the ECEF and east-north-up frames, attitudes to true north), moved out of
  `crates/core`: the engine runs them in the map, the SDK's built-in CRSs through its WebAssembly module (embedded in
  the package, compiled the first time a CRS needs it, its calls synchronous, the bulk paths one call for all their points), the
  native command line `crates/tools` before the map. The geoid's grids are described by a manifest read when the crate is
  built. _Why_: one source of truth per domain, kept by people who need not know the engine
  ([changing the geodesy](./contribute/geodesy)); the map and the data prepared for it give the same numbers, checked
  against PROJ (`isard proj-check`, [#497](https://github.com/IGNF/isard/issues/497)).
- **The engine's I/O behind ports** ([#500](https://github.com/IGNF/isard/issues/500)), _done_. What the engine asks
  of its host (the clock, the tasks, the warnings, the network, the decoded images) goes through
  `isard_engine::host`, the browser's and a native app's implementations behind it; `renderers/wgpu` built natively
  (wgpu's Vulkan, Metal, DirectX 12), the native scenes drawn headless in its tests, the native app (`apps/native`)
  its first native host. _Why_: the engine tested without a
  browser and usable from a native host, the web modules within their size budgets and their pictures unchanged.
- **A frame's draw list from the pure core** ([#501](https://github.com/IGNF/isard/issues/501)). _Today_: most layers
  live in `crates/scene`, their draws in the core's lists, drawn by wgpu and Metal alike; a few still prepare and
  encode themselves with wgpu's types (the part of the frame the scene places but does not describe yet). As the
  first ones did, the extrusions and the vector tiles' blocks: their `prepare` makes a draw list in the core's types (`isard_core::draw`: a draw per batch, or per raised sublayer and
  tile, in view, its material `Blocks` with whose blocks they are, its mesh and bindings by handle, its ranges of
  indices, the passes it takes part in), which the backend encodes in each of them (`render::draw`: the material's
  pipelines, the handles resolved by the layer; a vector style's blocks a part of its list at a time, between its
  fills and lines), at no cost measured; the frame's
  passes, what each reads and writes, described in `isard_core::draw::graph` and checked in order by its tests, the
  engine's frame not yet run from it. What a layer keeps on the GPU goes through a port of the core too
  (`isard_core::draw::gpu`, [#529](https://github.com/IGNF/isard/issues/529)): buffers and tables made and written
  from the bytes the layer already has, held by owned handles that go back to the backend when dropped (freed at the
  next frame, once no list names them), the groups binding them made and kept by the backend (`render::draw::memory`);
  the feature tables, the extrusions and a network's node values are on it so far. _Target_: `prepare` produces the
  layer's part of the frame's draw list in the core's types (meshes, instances, materials, the passes it takes part in), a backend encodes
  it, the passes of `render/passes` a render graph; the specialised materials kept; extrusions first, measured. _Why_:
  what a frame draws tested without a GPU, the renderer one backend of it, at no cost per frame (`bun run perf`
  unchanged against `main`).
- **A second renderer** ([#529](https://github.com/IGNF/isard/issues/529)), on #501. _Today_: `isard-metal` draws the
  native scenes' frame from the scene's lists (`crates/scene`, `crates/engine`), compared image by image with wgpu's,
  and the native app on it (`--backend metal`); Vulkan next. _Target_: the whole frame of the native scenes drawn by `isard-metal` (Metal without wgpu, the same WGSL
  translated to MSL by naga) and compared image by image with wgpu's; the scene (the `Engine`, its page API, the
  layers' state and `prepare`) a crate of its own without a GPU, the backends drawing its lists from the resources it
  describes. _Why_: the proof that replacing the renderer in ten years means writing one backend, and a check now that
  nothing of wgpu leaks into the scene. Native backends for Linux (Vulkan) and Windows (DirectX 12) may follow the same
  way, so what the backends share stays in the core and names no API: the lists, the memory port, the WGSL (naga
  writes MSL, SPIR-V and HLSL alike), the view's uniforms.
- **Pushed data in one columnar model** ([#502](https://github.com/IGNF/isard/issues/502)). _Today_: the application's
  data goes straight to GPU-ready arrays (f32 relative to an origin, the style texels of `crates/core/src/style.rs`).
  _Target_: a columnar model in GeoArrow's layout between the input and the layers (f64 positions, indices, feature ids,
  typed attribute columns, transferable to the workers), each consumer deriving its own form (GPU buffers, Canvas 2D
  paths, an export, picking's attributes); the direct path kept for vector tiles and 3D Tiles. _Why_: one
  representation of the data for drawing it, exporting it and analysing it.
- **Virtual texturing** ([#503](https://github.com/IGNF/isard/issues/503)). _Today_: a texture array per raster source,
  least recently used first (`render/layers/raster.rs`), page tables (`crates/core/src/raster/page.rs`,
  `render/shared/overlay.rs`), a stack of up to four sources (`raster::STACK`) in one instanced call (`crates/scene/src/ground.rs`, drawn by
  `render/layers/raster/pass.rs`); the
  3D Tiles drawn with their own textures, a draw per tile. _Target_: one cache of pages shared by the rasters and the
  3D Tiles' textures, its loads driven by a low-resolution feedback pass read back as picking is, the 3D Tiles sharing
  a pipeline drawn together. _Why_: fewer draws, and loads that follow what the screen samples, within WebGL2's limits
  (256 layers per texture array guaranteed).

## Building and packaging

`bun run build` (`scripts/build/build.ts`) compiles the crates to their modules, generates their bindings
(wasm-bindgen), optimises them (wasm-opt), compiles the package's TypeScript, bundles the two workers on their own, and
checks the gzipped sizes against their budgets (`scripts/build/size.ts`): a build over budget fails. The npm package
ships the modules, the workers and the ES modules side by side; `engine-loader.ts` finds them next to itself, at the
`assetsUrl` given, or where the [Vite plugin](./guide/getting-started#with-a-bundler) copied them.

The [develop guide](./guide/develop) has the commands, the tests (Rust natively, TypeScript with `bun test`, the examples
in a headless browser against recorded data) and the release.
