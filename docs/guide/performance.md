# Performance

Isard is built for maps where everything changes at every mouse move. What makes it fast:

- **Geometry uploaded once, only the view drawn.** A network is cut into pieces sorted by square of a 256 × 256 grid;
  each frame draws only the squares in view (a quadtree descent against the frustum, a few draw calls for runs of
  squares). Of 2 million pieces around Paris, about 18,000 are drawn at zoom 14.
- **Values in textures.** New values are one upload of 4 bytes per node (or per feature); colors, ramps, widths,
  filters are read by the shaders. Restyling never touches the geometry.
- **Worked out per pixel.** Along an edge with costs, a point takes the quickest way there, min(t(A) + cost from A,
  t(B) + cost from B): an edge reached from both ends shows where the two fronts meet.
- **One draw call for the ground.** The raster layers of a stack (basemap, hillshade…) share texture arrays and are
  composited in one fragment shader, each pixel shaded once.
- **Frames on demand.** Nothing runs while idle, a mouse moving over the map included: a frame is drawn for the
  pointer only when something listens to `hover` or `hoverfeature`, and the hover listener runs in the frame it
  draws. `pick` and `pickFeature` resolve a frame or two later, the main thread never waiting for the GPU; on hover,
  `hoverfeature` picks in the frame the pointer moves in.
- **Work off the main thread.** Images decoded by the browser, 3D Tiles decoded in workers (Draco, meshopt, KTX2),
  vector tiles read, styled and cut in workers, their labels shaped there, each worker keeping its share of the source
  tiles. The Terrarium and Terrain-RGB relief is decoded there too. With `workers: false`, all of it runs in the page.
- **Rasters of another grid drawn by the GPU** (longitudes and latitudes, Lambert-93…): the engine plans each tile (289
  points projected), and the GPU draws it from its source tiles.
- **Less WebAssembly for most maps.** The engine is one module, 3D Tiles included
  (`isard_webgpu_bg.wasm`). The other modules are loaded by the
  workers when first needed: the 3D Tiles module (`isard_tiles3d_bg.wasm`) with the first tile, the Draco
  decoder (`isard_draco_bg.wasm`) and KTX2 transcoder (`isard_ktx2_bg.wasm`) with the first tile that has them, the LAZ
  decoder of point clouds (`isard_points_bg.wasm`) with the first node, the vector tiles module (`isard_vector_tiles_bg.wasm`) with the first
  vector tile, the grid module (`isard_grid_bg.wasm`)
  with the first GRIB2 or NetCDF file or the first streets' wind. The
  modules are built without WebAssembly SIMD: measured on the streets' wind (300 sweeps over 300 × 300 cells), 219 ms
  without it and 215 with it, its sweeps depending on each other as the LAZ decoding and the triangulation do; the 2 %
  is not worth leaving out Safari before 16.4.
- **Labels placed as MapLibre's.** Their collisions are worked out every 300 ms while the map moves (and at once
  when it stops), in a grid of 16-pixel cells; in between only the labels shown follow the camera. While it moves, a
  placement is worked out over several frames, 2 ms of each (for the camera of the frame it started in), and shown
  once whole, as MapLibre's `PauseablePlacement`; a tile's new labels do not set one off, those there already
  following the camera until it. Over a drag of the 3D vector example (thousands of candidates along the streets,
  one box per glyph of a curved text), the placement takes 0.8 to 1 ms of a frame (95th percentile), 2.6 at most:
  bounded by its budget, not by the device's speed.
- **No holes, no backlog.** Missing tiles covered by their nearest ancestor or descendants, coarse tiles first, stale
  requests aborted, transient errors retried, arrivals uploaded within a budget per frame, foveated loading and skipped
  levels during flights.

## Quality

Which settings for a laptop's integrated GPU or a phone, and what each one costs and saves, with diagrams:
[Weaker GPUs and phones](./devices).

A weaker device (an integrated GPU, a phone) may not keep up with a 3D city. `quality` says what the map draws less
of (`GeoMapOptions.quality`, `map.setQuality`, `<IsardMap quality>`):

| Level | Pixels | Sun's shadows | 3D Tiles far away | Vector tiles toward the horizon |
|---|---|---|---|---|
| `'high'` (default) | the device's pixel ratio | yes | as their `maxScreenSpaceError` says | to the horizon |
| `'medium'` | at most 1.5 a CSS pixel | yes | 1.5 times coarser | up to 3 times the screen center's distance |
| `'low'` | one a CSS pixel | none (the sun's light and the night stay) | 2.5 times coarser | up to 3 times the screen center's distance |

`'auto'` keeps a moving map fluid by itself, on a weak device or beside a game that takes the GPU. It reads the time
between the frames of a move (WebGPU does not say that the GPU is busy) and aims at 60 frames a second:

- **Slow frames** (under some 45 a second over half a second) lower the pixels first: 2, 1.5, 1 or 0.75 a CSS pixel, as
  few as the frames ask for. Only a moving map is drawn so: standing still, it is sharp again after 200 ms, before
  `'idle'`. The next move starts with the pixels of the last one.
- **Still slow** with the fewest pixels, it goes down to `'medium'`, then `'low'`, for the shadows and the detail. When
  it is the page's main thread that is slow, fewer pixels do not help: the levels go down at once, the pixels stay.
- **Fast frames** bring everything back a step at a time, the levels first. Each step up is a try: a fast frame does not
  say what more pixels would cost. The first try comes after 3 seconds; one that fails goes back at once and
  the next waits twice as long, up to a minute.
- **Nothing helps** (a slow page, a display kept at 30 frames a second to save the battery): all of it is drawn again.

The `'quality'` event tells the changes of level, not those of the pixels. At rest `'auto'` draws the device's pixels
whatever its level. A map that moves without its camera (models along their paths, a flow) is not
adapted: `targetFrameRate` is for it.

A high-density
screen draws four times the pixels of its CSS size; the sun's shadows draw the solid scene twice more (the sun's map,
the camera's depth): those two are where a weak GPU gains the most. A tilted view of a city holds its vector tiles out to
the horizon, each one its whole detail over square kilometres and mostly above the screen's top edge: stopping them at
three times the screen center's distance leaves the view as it was and saves a phone's memory (Paris tilted 65°: a
page of 940 MB against 720, where iOS closes a page past about a gigabyte). As the map moves, a page also grows with
its workers, each one its own heap, its decoded tiles and its modules: `'medium'` runs two of them (keeping 64 MB
of decoded tiles), `'low'` one (32 MB), against up to four (192 MB) at `'high'` (Paris tilted on a phone, twelve moves: 640 MB instead of
over a gigabyte).

Over the relief, a vector style's fills and lines (`vectors()`) are drawn by the engine into the ground's pages, at every
quality, its buildings and circles as geometry; the quality changes what the table says, not how they are drawn.

```ts
const map = await GeoMap.create(element, { quality: 'auto' });
map.on('quality', ({ quality }) => console.log('level:', quality));
```

### Frame rate

The browser shows the canvas on the display's refresh (`requestAnimationFrame`): there is no vsync to turn off, and a
moving map draws at 60 frames a second, 120 on a ProMotion screen. A map at rest draws nothing. A map that keeps
moving (models along their paths, a flow, the clock playing) keeps the GPU busy all along; `targetFrameRate`, as Cesium's, draws it on
fewer of the display's refreshes (`GeoMapOptions.targetFrameRate`, `map.setTargetFrameRate`, `<IsardMap targetFrameRate>`), for
a laptop on battery or a phone that heats:

```ts
const map = await GeoMap.create(element, { targetFrameRate: 30 });
map.setTargetFrameRate(undefined); // the display's rate again
```

The frames are drawn on the refreshes that fall on the cap's beat: 30 on a 60 Hz display every other one, 60 on a
144 Hz display 60 a second on average; 45 on a 60 Hz display falls between, every other refresh at times. The clock,
the flows and the models' clips step in those frames only, their time still the page's. A resize still draws at once,
and `quality: 'auto'` judges a capped map's frames against the cap, not against 60 a second.

### Antialiasing

The canvas is multisampled by default (`antialias: true`): the edges of the buildings, 3D Tiles and models are smooth.
Each pixel is then blended once a sample: on an integrated GPU, a wide translucent layer drawn many times over the same
pixels costs up to four times as much. Lines, networks and their halos smooth their own edges in their shaders and do
not need it. `antialias: false` (MapLibre's default) is set at creation:

```ts
const map = await GeoMap.create(element, { antialias: false });
```

An IGN application (issue #138), the network of Île-de-France with a halo 46 px wide at zoom 12, on an Intel UHD (TGL GT1),
1864 × 943: its camera moves at 21 – 22 fps (95th percentile 133 ms, frames up to 433 ms) multisampled, 53 fps
(95th percentile 33 ms) without; at zoom 12 over Paris, a still camera draws a frame in 117 ms against 33. A network's
halo is besides drawn at half the resolution and laid over the frame (on flat ground, outside a swipe), its values
worked out at its vertices: a quarter of its pixels to blend, its blur the same.

## Measured

An IGN application, an accessibility map of the French regions with their transit networks, on MapLibre and on Isard (a
trial branch), on an Intel UHD (TGL GT1), Chromium, 1280 × 800:

| | MapLibre | Isard |
|---|---|---|
| Ready | 8.5 – 9.9 s | 6.7 – 8.4 s |
| Hover sweep, frames over 33 ms | 5 – 7 % | 2.7 – 8 % |
| Hover sweep, 95th percentile | 30 – 37 ms | 18 – 35 ms |
| JavaScript downloaded | 1.25 MB + 508 KB worker | 285 KB + 654 KB of WebAssembly |

## A report of a running map

`map.report()` tells where a map built on isard spends its time, for its users and its developers: it records the map
for a few seconds (`{ seconds: 5 }` by default; move it meanwhile, a map standing still draws nothing), then reads its
layers, and names the causes of slowness it finds, each with what to do about it.

```ts
const report = await map.report({ seconds: 5 });

report.limit; // { by: 'gpu' | 'main-thread' | 'network' | 'other' | 'none', message }: what holds the map back
report.frames; // frames a second (from their mean interval), their intervals, the engine's time a frame on the main thread, those drawn for nothing
report.gpu; // the GPU's time a frame by part: the backdrop, the ground, each layer, the shadows
report.requests.hosts; // each server: requests, bytes, failures, durations; whether it serves WMS
report.causes; // [{ code: 'wms', severity: 'medium', message: '…', remedy: 'the same layer as WMTS…' }, …]
JSON.stringify(report); // whole, its layers by id and kind: for an issue
```

`limit` says where to look first: the GPU (the frames wait on it), the main thread (the engine's work a frame, or
long tasks), the network (the frames are fine, the data waits on its servers), or something else: frames slow while
neither the GPU nor the engine works, the page's own work between frames, a browser slowing the tab down, or a
machine busy elsewhere (a shared or remote desktop, another heavy tab).

| Cause | Found when | What to do |
|---|---|---|
| `slow-frames` | the frames are under 40 a second | the causes with it; the page's own work between frames if none |
| `gpu-bound`, `cpu-bound` | the frames miss the display's rate (under 55 a second) and the GPU or the main thread takes them | lower the quality, lighten the costliest layer; work of the page's each frame to a shader or a worker |
| `gpu-layer` | a layer takes most of the GPU's time | by its kind: a coarser `maxScreenSpaceError`, a lower `pointBudget`, fewer raster layers stacked… |
| `long-tasks` | the main thread is held (Chromium only) | large data decoded or computed in a worker, long work cut into pieces |
| `still-frames` | frames are drawn while nothing moves nor loads | `requestRender` only when something changed, not in an animation loop |
| `slow-server`, `wms`, `failed-requests`, `heavy-requests` | a server answers slowly, draws WMS on request, fails, sends heavy tiles | a CDN or tiles made in advance; WMTS for WMS; the URLs and access checked; compressed data |
| `many-tiles` | a 3D Tiles layer draws hundreds of tiles at once | the dataset built with coarse levels of detail |
| `rasters-waiting`, `memory-full` | tiles waiting on their server, the GPU memory budget full | a faster server, a larger `memory` |

It costs nothing outside a report. While it records, the page and its workers observe their requests (resource
timings: a server hides their bytes without `Timing-Allow-Origin`), and the GPU times the frames' parts over the last
third, each part drawn in a pass of its own (a layer's passes off the frame, the splats' projection or the points' EDL,
counted to its layer): slower, which is why the frames are measured before. The GPU's time needs
WebGPU's `timestamp-query`, its parts adding up to more than the frame on a GPU drawing by
tiles (Apple's). The example [Performance report](../examples/perf-report) shows a report after another.

## Profiling

`bun run profile` tells whether a scene is bound by the CPU and the graphics API or by the GPU. It plays camera moves
on a page (a pan, a zoom out of three levels and back, a turn, a tilt) and gives for each one the frames per second and
their intervals, the draw calls, programs, textures bound and other state changes a frame, the engine's CPU time a frame
and its GPU time a frame, in all and by part: the backdrop, the ground, each layer, the shadows.

```sh
bun run profile vector-3d --angle=vulkan        # an example, headless on the GPU (Linux)
bun run profile --url=http://127.0.0.1:5173/    # any page using isard, an application's
PROFILE=1 bun run build                         # an engine whose functions keep their names
```

Many draws and state changes and milliseconds of CPU a frame point to the API; a GPU time over 16 ms with a few
milliseconds of CPU points to the GPU, and its parts say which layer. The GPU's parts need WebGPU's `timestamp-query`.
In a page, the same from code: `map.setGpuTiming(true)`, then `map.gpuTimings()` after a few
frames. The script finds a page's map by a hook: with `window.__isardProfile` set before isard loads, every map made is
kept in `window.__isardMaps`.

The functions of the engine keep their names in a `PROFILE=1` build: the browser's performance panel then shows the
Rust functions of the WebAssembly by name.

## The benchmark of the repository

`bun run build:bench && bun scripts/dev/serve.ts`, then open http://127.0.0.1:5180/bench/ (or the "Benchmark" link of the demo), pick a scene and press
**Run the benchmark**; or from the command line, `bun run build:bench`, then `bun run bench <scene>`. The same scenario
plays with each engine in turn, in a 1280 × 800 frame. Each result names the version that ran, read from the engine:

| Engine | Setup |
|---|---|
| Isard | this repository |
| iTowns 2.46.1-next.74 | the version of an IGN application, with 3d-tiles-renderer 0.5.3 forced as that application does (`overrides`): with its own 0.4.28 the 3D Tiles queue never starts |
| 3DTilesRendererJS 0.5.3 | ortho through `XYZTilesOverlay` on a `GeneratedSurfacePlugin` ellipsoid, continuous rendering as in its examples (the Lille photomesh only) |
| CesiumJS | `CesiumWidget` without Cesium ion: the ortho through `WebMapTileServiceImageryProvider`, the relief through a `CustomHeightmapTerrainProvider` reading the same grids as iTowns (no COPC: not in the LiDAR HD) |
| Horizon | Siradel's engine (C++ in WebAssembly, WebGL2, MIT): the ortho and the RGE ALTI through its WMTS provider, in the relief only (its 3D Tiles are 1.0 only: Bâtiments 3D, 1.1, refused; the Lille mesh's tileset read but none of its tiles requested, no error said; no COPC); it tells no loading state, so a view is complete when its downloads, the page's and its threads', have been quiet for a second (`network.ts`), and it does not count its 3D tiles drawn |

**The 3D scenes** (issue #178), each the same data and poses for every engine, given as target, distance, tilt and
heading and converted for each, the same field of view (36.87°):

| Scene | `?scenario=` | Data | Same settings |
|---|---|---|---|
| Lille photomesh | `tiles3d` (default) | the Géoplateforme's ortho, the MEL's photomesh (3D Tiles) | screen-space error 8 px |
| Bâtiments 3D | `buildings` | the ortho over the IGN's relief, Bâtiments 3D colored by their height to the eaves | screen-space error 16 px, the same ramp |
| LiDAR HD | `lidar` | the ortho over the relief, one COPC file of the LiDAR HD (the Île de la Cité, 29 million points) | 2 million points, 2 px, screen-space error 1.5 |
| Relief | `relief` | the ortho over the IGN's relief (RGE ALTI; iTowns: the SRTM3 far, the RGE ALTI from level 11, as its Géoplateforme examples) | — |

Phases: the view of France until complete, a 6 s flight to the scene, wait until complete, a 10 s orbit, wait until
complete, a 6 s flight back, then a jump to a spot of the scene never seen (Vieux-Lille, Montmartre, Notre-Dame, the
Écrins), until complete.

Measured per phase on the main thread: frames per second, frame interval (median, 95th and 99th percentiles), share of
frames over 33 ms, long tasks (over 50 ms), time until the basemap, the 3D data and both are complete. For the whole
run: the time to the first image (a tile of the ground drawn, from the page's start), the JavaScript heap, JavaScript
and WebAssembly in the page and its workers (`measureUserAgentSpecificMemory`: the benchmark's pages are cross-origin
isolated), and the GPU memory each engine allocates, counted at the API the same way for all (`gpu-memory.ts`: WebGPU's
buffers and textures, WebGL's buffers, textures and renderbuffers, a multisampled WebGL canvas's samples; until
2026-12-02 an image given to `texImage2D` was counted as a texture of 6408 × 5121 texels, so the WebGL engines' GPU
memory below is overstated wherever they upload images that way). `bun run
bench` adds the bytes downloaded in each phase, the workers' included, as Chrome counts them on the wire.

Two rounds: the first warms the servers, the second, in reverse order, is the reference; `bun run bench` opens each run
in a browser context of its own (an empty cache: what an engine shows, it downloads). The IGN's Bâtiments 3D answer the
pages of a few origins only: the benchmark's servers relay them (`/proxy/bat3/`), the same for every engine.

### Results

Measured on an Apple M5 (Chrome, headless, WebGPU for isard, WebGL2 for the others), 1280 × 800, `bun run bench`,
the second round, on 2026-12-02 with CesiumJS 1.147.0, three.js 0.182 and Horizon 26.1.1 (the LiDAR HD on
2026-11-04, its GPU memory overstated as said above). The loading times follow the servers' load: from a run to the
next they changed by up to five times; the frames and the memory hold.

| Lille photomesh | isard | iTowns | 3DTilesRendererJS | CesiumJS |
|---|---|---|---|---|
| Frames while moving (mean of the moves) | 60 fps | 57 fps | 60 fps | 60 fps |
| Worst move's frame p95 | 16.7 ms | 33.3 ms | 16.7 ms | 16.7 ms |
| Main thread blocked (long tasks) | 0 ms | 53 ms | 0 ms | 0 ms |
| First image | 0.2 s | 0.2 s | 0.2 s | 0.4 s |
| France complete | 1.8 s | 1.7 s | 10.2 s | 2.4 s |
| Lille complete after the flight | 3.0 s | 3.3 s | 20.9 s | 2.7 s |
| Vieux-Lille complete after the jump | 1.9 s | 2.5 s | 10.8 s | 2.3 s |
| Downloaded (whole run) | 64 MB | 61 MB | 51 MB | 46 MB |
| JavaScript + WebAssembly, workers included | 62 MB | 176 MB | 629 MB | 134 MB |
| GPU memory allocated | 158 MB | 482 MB | 274 MB | 341 MB |

| Bâtiments 3D | isard | iTowns | CesiumJS |
|---|---|---|---|
| Frames while moving, worst p95; main thread blocked | 60 fps, 16.7 ms; 0 ms | 57 fps, 33.3 ms; 53 ms | 59 fps, 16.7 ms; 105 ms |
| France complete, the Opéra after the flight, Montmartre after the jump | 1.1 s, 2.7 s, 2.5 s | 5.2 s, 4.8 s, 5.8 s | 4.8 s, 12.2 s, 11.7 s |
| Downloaded; JavaScript + WebAssembly; GPU | 219 MB; 303 MB; 493 MB | 211 MB; 936 MB; 274 MB | 135 MB; 202 MB; 563 MB |

| Relief and orthophotos | isard | iTowns | CesiumJS | Horizon |
|---|---|---|---|---|
| Frames while moving, worst p95; main thread blocked | 60 fps, 16.7 ms; 0 ms | 56 fps, 33.3 ms; 205 ms | 60 fps, 16.7 ms; 0 ms | 60 fps, 16.7 ms; 0 ms |
| First image | 0.2 s | 0.2 s | 0.3 s | 10.0 s |
| France complete, the Mont Blanc after the flight, the Écrins after the jump | 2.0 s, 0.8 s, 1.7 s | 2.5 s, 9.9 s, 9.6 s | 5.0 s, 3.4 s, 7.5 s | 11.7 s, 4.3 s, 3.8 s |
| Downloaded; JavaScript + WebAssembly; GPU | 49 MB; 10 MB; 159 MB | 102 MB; 260 MB; 410 MB | 101 MB; 265 MB; 766 MB | 45 MB; 907 MB; 256 MB |

| LiDAR HD (2026-11-04) | isard | iTowns |
|---|---|---|
| Frames while moving, worst p95; main thread blocked | 60 fps, 16.7 ms; 0 ms | 60 fps, 16.7 ms; 58 ms |
| France complete; Notre-Dame after the jump | 0.9 s; 4.1 s | 11.4 s; not within 40 s |
| Downloaded; JavaScript + WebAssembly; GPU | 63 MB; 9 MB; 214 MB | 43 MB; 151 MB; 194 MB |

Horizon's first image waits for the Géoplateforme's whole WMTS capabilities (3 MB, read before any tile: its WMTS
provider takes a capabilities URL), and its 907 MB of WebAssembly are the memory it reserves at its start (448 MB at
least, shared by its threads), not what it fills.

What it says: isard, CesiumJS and Horizon keep their frames at 60 without blocking their main thread in the Lille mesh
and the relief (CesiumJS blocks it 105 ms in Bâtiments 3D), iTowns drops some (33 ms frames, up to 205 ms blocked).
isard completes its views first in Bâtiments 3D and the relief, by several seconds after a flight or a jump; in the
Lille mesh isard, iTowns and CesiumJS are within a second of each other (CesiumJS 0.3 s ahead after the flight).
isard holds the least JavaScript and WebAssembly everywhere (its data on the GPU), and the least GPU memory in the Lille
mesh and the relief; in Bâtiments 3D it holds more than iTowns, which keeps fewer tiles. Over the point cloud, isard's
view after the flight keeps refining past 40 s (more nodes within its budget than iTowns draws: 2 against 1.5 million
points). To be measured on a modest GPU (an integrated Intel, `--angle=vulkan`) and in a window.


**Camera moves** (`/bench/?scenario=moves`, issue #138): isard against MapLibre GL JS over PLAN IGN grey drawn
from its vector tiles (the Géoplateforme's style, flat, no hillshade), from Saint-Mandé: a pan, a zoom out to 12, a pan
to Paris, a zoom in to 15.5, a rotation, a tilt to 60°, back; the camera set each frame. Per phase, besides the frames:
the worst frame, the frames over 50 ms, and the calls to the GPU and bytes uploaded a frame, counted at the API of each
(`gpu-calls.ts`: WebGPU's for isard, WebGL's for MapLibre). An engine whose calls cannot be counted shows "not
measured". `bun run perf moves` runs it from the command line (`--headed` in a window, `--angle=vulkan` headless on
the GPU).

Run it on a real GPU: in a headless browser rendering on the CPU (SwiftShader), the GPU-heavy engines are penalized
far beyond reality, and 3DTilesRendererJS sometimes draws a black frame there. Pages can be opened alone, holding a pose
to check what an engine shows: `/bench/itowns.html?scenario=relief&still=target` (`still=jump`, `still=france`,
`?logdepth=1` for 3DTilesRendererJS).
