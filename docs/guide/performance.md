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
  draws. `pick` and `pickFeature` wait for the GPU: on hover, `hoverfeature` picks without waiting.
- **Work off the main thread.** Images decoded by the browser, 3D Tiles decoded in workers (Draco, meshopt, KTX2),
  vector tiles drawn in workers on CPU canvases (an opaque tile moved out of its canvas without a copy, no read-back
  on the main thread at the upload), each worker keeping its share of the decoded tiles. The same workers turn the
  colors of the Terrarium and Terrain-RGB relief into altitudes (256 × 256 a tile, moved to the page without a copy)
  and draw the rasters reprojected from another grid (longitudes and latitudes, Lambert-93…: each tile planned in the
  page, 289 points projected, then sampled in a worker from the source tiles each worker keeps); with `workers:
  false`, both run in the page. The basemap's labels are shaped in the page, each vector tile's once
  while it is kept: as the view moves, only the labels of the tiles that come into view are shaped.
- **Less WebAssembly for most maps.** The engine comes in two builds: without 3D Tiles (`isard_core_bg.wasm`, 278 KB
  gzipped), loaded by every map, and with them (`isard_bg.wasm`, 452 KB), loaded for the first 3D Tiles layer,
  model or point cloud (that move costs a download and a stall of a frame or two, the map being rebuilt on the new
  engine; `tiles3d: true` avoids it for a map that shows 3D Tiles at once, `tiles3d: 'preload'` downloads and compiles the full engine once
  the map is idle: see [3D Tiles](../layers/tiles3d#the-engine-with-3d-tiles)). The other modules are loaded by the
  workers when first needed: the LAZ decoder of COPC point clouds (`isard_points_bg.wasm`, 43 KB) with the first COPC
  chunk, the tessellation of the vector tiles drawn as geometry (`isard_tess_bg.wasm`, 37 KB) with the first of them,
  the grid module (`isard_grid_bg.wasm`, 68 KB) with the first GRIB2 or NetCDF file or the first streets' wind. The
  modules are built without WebAssembly SIMD: measured on the streets' wind (300 sweeps over 300 × 300 cells), 219 ms
  without it and 215 with it, its sweeps depending on each other as the LAZ decoding and the triangulation do; the 2 %
  is not worth leaving out Safari before 16.4.
- **Labels placed as MapLibre's.** Their collisions are worked out every 300 ms while the map moves (and at once
  when it stops), in a grid of 16-pixel cells; in between only the labels shown follow the camera. Over a drag of
  the 3D vector example (thousands of candidates along the streets, one box per glyph of a curved text), the main
  thread spends 1.7 ms a frame.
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

`'auto'` starts high and steps a level down each time the frames of a move stay slower than some 40 a second for a
couple of seconds (a slow load does not count: the map was still), telling it by the `'quality'` event; it never steps
up by itself (at the display's rate, a fast frame tells nothing of what a finer level would cost). A high-density
screen draws four times the pixels of its CSS size; the sun's shadows draw the solid scene twice more (the sun's map,
the camera's depth): those two are where a weak GPU gains the most. A tilted view of a city holds its vector tiles out to
the horizon, each one its whole detail over square kilometres and mostly above the screen's top edge: stopping them at
three times the screen center's distance leaves the view as it was and saves a phone's memory (Paris tilted 65°: a
page of 940 MB against 720, where iOS closes a page past about a gigabyte). As the map moves, a page also grows with
its workers, each one its own heap, its decoded tiles and its modules: `'medium'` runs two of them (keeping 32 decoded
tiles), `'low'` one (16), against up to four (96) at `'high'` (Paris tilted on a phone, twelve moves: 640 MB instead of
over a gigabyte).

```ts
const map = await GeoMap.create(element, { quality: 'auto' });
map.on('quality', ({ quality }) => console.log('drawing less:', quality));
```

### Antialiasing

The canvas is multisampled by default (`antialias: true`): the edges of the buildings, 3D Tiles and models are smooth.
Each pixel is then blended once a sample: on an integrated GPU, a wide translucent layer drawn many times over the same
pixels costs up to four times as much. Lines, networks and their halos smooth their own edges in their shaders and do
not need it. `antialias: false` (MapLibre's default) is set at creation:

```ts
const map = await GeoMap.create(element, { antialias: false });
```

geo-reach (issue #138), the network of Île-de-France with a halo 46 px wide at zoom 12, on an Intel UHD (TGL GT1),
1864 × 943: its camera moves at 21 – 22 fps (95th percentile 133 ms, frames up to 433 ms) multisampled, 53 fps
(95th percentile 33 ms) without; at zoom 12 over Paris, a still camera draws a frame in 117 ms against 33. A network's
halo is besides drawn at half the resolution and laid over the frame (on flat ground, outside a swipe), its values
worked out at its vertices: a quarter of its pixels to blend, its blur the same.

## Measured

geo-reach, an accessibility map of the French regions with their transit networks, on MapLibre and on Isard (a
trial branch), on an Intel UHD (TGL GT1), Chromium, 1280 × 800:

| | MapLibre | Isard |
|---|---|---|
| Ready | 8.5 – 9.9 s | 6.7 – 8.4 s |
| Hover sweep, frames over 33 ms | 5 – 7 % | 2.7 – 8 % |
| Hover sweep, 95th percentile | 30 – 37 ms | 18 – 35 ms |
| JavaScript downloaded | 1.25 MB + 508 KB worker | 285 KB + 654 KB of WebAssembly |

## Profiling

`bun run profile` tells whether a scene is bound by the CPU and the WebGL API or by the GPU. It plays camera moves on a
page (a pan, a zoom out of three levels and back, a turn, a tilt) and gives for each one the frames per second and
their intervals, the draw calls, programs, textures bound and other state changes a frame, the engine's CPU time a frame
and its GPU time a frame, in all and by part: the backdrop, the ground, each layer, the shadows.

```sh
PROFILE=1 bun run build                         # an engine that times its frames on the GPU, its functions named
bun run profile vector-3d --angle=vulkan        # an example, headless on the GPU (Linux)
bun run profile --url=http://127.0.0.1:5173/    # any page using isard, an application's
```

Many draws and state changes and milliseconds of CPU a frame point to the API; a GPU time over 16 ms with a few
milliseconds of CPU points to the GPU, and its parts say which layer. The GPU's parts need the engine built with
`PROFILE=1` (timer queries, `EXT_disjoint_timer_query_webgl2`); the engines published leave them out. In a page, the
same from code: `map.setGpuTiming(true)`, then `map.gpuTimings()` after a few frames. The script finds a page's map by
a hook: with `window.__isardProfile` set before isard loads, every map made is kept in `window.__isardMaps`.

The functions of the engine keep their names in a `PROFILE=1` build: the browser's performance panel then shows the
Rust functions of the WebAssembly by name.

## The benchmark of the repository

`bun run dev`, then open http://127.0.0.1:5180/bench/ (or the "Benchmark" link of the demo) and press **Run the
benchmark**. The same scenario plays with each engine in turn, in a 1280 × 800 frame:

| Engine | Setup |
|---|---|
| Isard | this repository |
| iTowns 2.46.1-next.72 | the version of junn-apps, with 3d-tiles-renderer 0.5.3 forced as junn-apps does (`overrides`): with its own 0.4.28 the 3D Tiles queue never starts |
| 3DTilesRendererJS 0.5.3 | three.js 0.182, ortho through `XYZTilesOverlay` on a `GeneratedSurfacePlugin` ellipsoid, continuous rendering as in its examples |

Same data (Géoplateforme ortho, Lille photomesh), same screen-space error (8 px), same field of view (36.87°), poses
given as target, distance, tilt and heading and converted for each engine. Phases: view of France until complete,
6 s flight to Lille, wait until complete, 10 s orbit, wait until complete, 6 s flight back.

Measured per phase on the main thread: frames per second, frame interval (median, 95th and 99th percentiles), share of
frames over 33 ms, long tasks (over 50 ms), time until the basemap, the 3D mesh and both are complete; and the
JavaScript heap.

Two rounds, about 10 minutes: the first warms the servers and the browser cache (the Lille mesh server answers a cold
file in about 15 s, which would penalize whichever engine runs first), the second, in reverse order, is the reference.

**Camera moves** (`/bench/?scenario=moves`, issue #138): isard against MapLibre GL JS 6.14 over PLAN IGN grey drawn
from its vector tiles (the Géoplateforme's style, flat, no hillshade), from Saint-Mandé: a pan, a zoom out to 12, a pan
to Paris, a zoom in to 15.5, a rotation, a tilt to 60°, back; the camera set each frame. Per phase, besides the frames:
the worst frame, the frames over 50 ms, and the WebGL calls and bytes uploaded a frame. `bun run perf moves` runs it
from the command line (`--headed` in a window, `--angle=vulkan` headless on the GPU).

Run it on a real GPU: in a headless browser rendering on the CPU (SwiftShader), the GPU-heavy engines are penalized
far beyond reality, and 3DTilesRendererJS sometimes draws a black frame there. Pages can be opened alone, holding a pose
to check what an engine shows: `/bench/itowns.html?still=lille` (`still=france`, `?logdepth=1` for 3DTilesRendererJS).
