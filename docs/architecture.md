---
aside: false
pageClass: wide-page
---

# Architecture

<ArchitectureDiagram />

Isard is a map engine in two halves: a **Rust core compiled to WebAssembly**, which owns the GPU (WebGPU through
wgpu, or its WebGL2 fallback), the camera
and every layer's state, and a **TypeScript SDK**, which owns the page (the canvas, events, overlays, workers,
network) and hands the core what it needs. This page follows the pieces from the outside in, then a frame and a tile
through them. The [layout of the repository](./guide/develop#layout) lists the folders.


## The engines

The core is built from six crates, five of them free of the GPU and I/O (tested natively):

| Crate | What it does |
|---|---|
| `crates/core` | the camera and its projections (globe, Mercator, first person), the bodies (Earth, Moon, Mars), the RAF20 geoid, the selection of tiles in view, label placement, polygons, the vector tiles made ready for the GPU (`vector_tiles`) |
| `crates/tiles3d` | the 3D Tiles tree and its traversal (refinement, implicit tiling), the decoding of b3dm, pnts and glb (meshopt, quantization, metadata) |
| `crates/pointcloud` | COPC point clouds: the LAS header, the octree hierarchy, its traversal; the LAZ decoder built apart |
| `crates/engine-wgpu` | the engine exported to JavaScript, on wgpu: the ground (rasters over the relief), the layers (`render/`, their shaders in WGSL), the passes (shadows and night, viewsheds, panoramas, custom layers), picking |
| `crates/tess` | the tessellation module: `isard_core::mesh::vector_tiles` exported for the basemap workers |
| `crates/grid` | GRIB2 and classic NetCDF files read into grids of longitudes and latitudes (a model's wind) |

It ships as six WebAssembly modules, loaded only when needed:

| Module | Size (gzip) | Loaded |
|---|---|---|
| `isard_webgpu_bg.wasm` | ~567 KB | by every map where the browser has WebGPU: the engine, 3D Tiles included |
| `isard_webgl2_bg.wasm` | ~1490 KB | instead, where the browser has no WebGPU: the same engine on wgpu's WebGL2 backend (shaders translated to GLSL by naga) |
| `isard_points_bg.wasm` | ~60 KB | in the decoding workers, with the first point cloud node: the LAZ decoder (COPC, EPT), Potree's DEFAULT nodes |
| `isard_potree_bg.wasm` | ~140 KB | in the decoding workers, with the first BROTLI Potree node: the same with Brotli and its dictionary |
| `isard_tiles3d_bg.wasm` | ~66 KB | in the decoding workers, with the first tile of a 3D Tiles layer or a model: its content decoded for the GPU (b3dm, glb, pnts, meshopt), the engine then only uploading it |
| `isard_sog_bg.wasm` | ~136 KB | in the decoding workers, with the first SOG file of splats (`addSplats`): the 3D Tiles module with a lossless WebP decoder |
| `isard_grid_bg.wasm` | ~68 KB | in the basemap workers, with the first GRIB2 or NetCDF file `map.readGrids` reads (its grids to the page) or the first `vectorTiles().streetWind` (the potential flow round the buildings) |
| `isard_tess_bg.wasm` | ~37 KB | in the basemap workers, with the first vector tile drawn as geometry (`vectors()`): its fills triangulated and its lines cut there, the code the engine would run on the main thread (`isard_core::mesh::vector_tiles`), which then only uploads them |

The engine holds no network code of its own beyond the raster downloads: it says what it wants (`wantedTiles`, the
3D Tiles and point cloud requests) and receives what arrives. Its state is plain Rust (the raster cache, the 3D Tiles
tree, styles, placement), in the crates without GPU so that it can be tested without a browser. WebGPU reads nothing
back at once: picking, what is under a point and the GPU timings come a frame or two later.

## The SDK

`packages/typescript` is the npm package. `GeoMap` (`src/map.ts`) is what an application holds; its parts live in
`src/map/`:

| Part | Role |
|---|---|
| `engines.ts` | the engine class (WebGPU, or its WebGL2 fallback), made asynchronously, and the decoding workers |
| `layer-stack.ts` | the drawing order of the layers, mirrored into the engine |
| `frame-loop.ts` | frames on demand: a frame is drawn only when something asked for it (a move, a tile, an animation) |
| `overlay-host.ts` | markers, popups, panels and controls positioned over the canvas after each frame |
| `hover-pick.ts` | what is under the pointer, read back a frame or two later without stalling the GPU |
| `workers.ts` | the shared pools of workers |
| `events.ts` | the map's listeners and the events they hear |
| `canvas.ts` | the canvas, its pixel ratio, the label canvas, a lost WebGL context watched |
| `basemap-layers.ts`, `raster-source.ts` | the basemap's layers, a raster's source (its tiles, grid or loader) |
| `layer-spec.ts` | `map.add({ type, … })`: a layer by its description |
| `credits.ts` | the credits of the layers shown |
| `engine-settings.ts`, `checks.ts` | the options sent to an engine; the checks of a basemap and a network |
| `symbol-atlases.ts` | the glyphs and icons of the symbol layers, moved to each new engine |
| `panorama-host.ts`, `viewshed.ts` | what the panoramas and the viewsheds need of the map |

Each `add…` method returns a **layer handle** (`src/layers/`, a file per kind of layer, `layers.ts` their base): a
thin object holding the layer's id in the engine and
sending it its data and style. The handles survive an engine change: after the GPU was lost (its device, or the
fallback's WebGL context), the map creates a new engine and every handle recreates its layer in it.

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
  table by type); the jobs are in `src/workers/basemap/` (the state they share, the images, the labels, the geometry,
  the trees, lamps and furniture, the streets' wind). On the page, `src/basemap/workerpool.ts` shares the workers
  among the vector tiles: a vector tile always goes to the same worker, which keeps it decoded.
- **`decoder.worker.js`** decodes 3D Tiles content with the engine's own module (compiled once on the main thread and
  shared), Draco geometry and KTX2 textures with their decoders (loaded on first use), its opaque JPEG and PNG
  textures compressed for the GPU (BC1 or ETC1, `crates/tiles3d/src/texture.rs`), and the COPC chunks of point
  clouds with the point cloud module. It transfers GPU-ready arrays back: the main thread only uploads them.

Their messages are typed in `src/workers/basemap/protocol.ts` and `src/decoding/protocol.ts`; the request headers of
the page's request rules (`src/util/requests.ts`) are sent to them, and to the engine: the headers by URL prefix
(`setRequestHeaders`) that every request carries, and on a closed network the origins allowed (`setAllowedOrigins`):
a request elsewhere is refused before it goes out, the workers reporting theirs to the page on a `BroadcastChannel`,
the engine asking the page's check before each of its own.

## A frame

```
 a move, a tile arrived, an animation ──► requestRender()
                                              │ (one frame per animation frame at most)
 frame-loop ──► Engine.render()
                 ├─ camera settled on the relief; tiles in view selected (isard_core::view::tiles)
                 ├─ labels placed, the top layer first, in one collision grid (isard_core::symbols::collision)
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

**Labels.** The page shapes them (`src/layers/glyphs.ts`, `icons.ts`): each label comes with its glyphs' quads, its
box and, for a text that follows its line's bends, the line around it. The engine places them
(`crates/core/src/symbols/placement.rs`): each anchor projected, its boxes (one per glyph for a curved
text) tested against the grid of 16-pixel cells shared by the symbol layers (`crates/core/src/symbols/collision.rs`), what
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

## Building and packaging

`bun run build` (`scripts/build.ts`) compiles the crates to the six modules, generates their bindings
(wasm-bindgen), optimises them (wasm-opt), compiles the package's TypeScript, bundles the two workers on their own, and
checks the gzipped sizes against their budgets (`scripts/size.ts`): a build over budget fails. The npm package
ships the modules, the workers and the ES modules side by side; `engine-loader.ts` finds them next to itself, at the
`assetsUrl` given, or where the [Vite plugin](./guide/getting-started#with-a-bundler) copied them.

The [develop guide](./guide/develop) has the commands, the tests (Rust natively, TypeScript with `bun test`, the examples
in a headless browser against recorded data) and the release.
