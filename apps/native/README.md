# isard-native

isard's map in a native window, without a browser, WebGPU or JavaScript: the map drawn through wgpu (Metal on
macOS, Vulkan on Linux, DirectX 12 on Windows), or on Metal without wgpu (`--backend metal`, macOS and iOS).

## Why it exists

The map's layers reach their host through ports (`crates/domain/layers/src/xyz/host.rs`) and the renderer draws on any
backend of `isard-rhi`. This application shows a real map drawn natively
([#528](https://github.com/IGNF/isard/issues/528)): the proof that the renderer stands without the browser, a base for a
desktop or embedded host, and a way to compare frames natively with the same map in Chrome. It depends on the crates of
`crates/` only, never on the page's (`bindings/`, checked by the lint); the SDK is not involved.

## Build and run

```sh
cargo run --release -p isard-native                   # Grenoble, the orthophotos
cargo run --release -p isard-native -- --basemap plan  # PLAN IGN instead
cargo run --release -p isard-native -- --center 2.3322,48.8705 --zoom 16.8 --pitch 62 --bearing -20   # Paris
cargo run --release -p isard-native -- --help
```

The Rust toolchain of `rust-toolchain.toml` is all it needs (no Bun, no wasm-bindgen). It builds on Linux and Windows
too; the demonstration targets macOS.

| Gesture | What it does |
|---|---|
| drag | pans, kept going on release |
| right drag, or Ctrl or Shift and drag | turns and tilts around what the cursor grabbed |
| wheel, two-finger scroll, pinch | zooms around the cursor (the wheel eased, the trackpad direct) |
| double click or double tap, with Shift | zooms in by a level around the cursor; out |
| two-finger rotation | turns |
| arrows, Shift and arrows | pan; turn and tilt |
| + - 0 | zoom in, out; face north |
| hover | prints the feature under the pointer when it changes |
| click, a finger's tap | prints the feature clicked: its layer, and a vector tile's style layer, source layer and properties |
| N | night and day |
| Escape | quits |

What is under the pointer is picked as the page's 'hoverfeature' and `map.pick` pick it: the map asked at once, its
answer read back a frame or two later, through the same picking pass on both backends
(`isard_graphic_engine::renderer::picking`), the feature's properties read from its source tile.

The rates, easings and inertia are the page's own code (`isard_map::navigation::controls`, through the engine's
`drag`, `release`, `wheel`, `key`, `flyKey`), the moves the navigation's (`pan`, `zoom_at`, `rotate`, `set_pivot`): the
camera behaves as in a browser, but for two things. No option puts the camera at street level, though the keys that fly
the eye there (W A S D E Q) are read. The system's setting for reduced motion is not read: the keys always ease the
camera, where the page jumps under `prefers-reduced-motion`. The `--backend metal` window reads its events through the same `src/app/controls.rs`
(its `Gestures` the navigation's calls with the map's surfaces), tested to give wgpu's camera for the same events.

`--profile` waits 15 s for the map to load, then runs the moves of `bun run profile` (a pan of a sixth of the screen, a
zoom out of three levels and back, a turn of 60°, a tilt of 15°, back) and prints the frame times per phase: the
frames a second and their intervals, the engine's CPU time a frame (`render`, as the page's 'render' event), the whole
frame on the main thread, the GPU time from the frame's timestamps and by part. `--screenshot out.png` draws the map
headless once loaded and writes it. With `--pick X,Y` it then prints what is at that point (CSS pixels), as a click
does.

`--projected-image JSON` throws a photo onto the scene from the camera that took it, and `--panoramas JSON` shows the
first of 360° photos as a panorama, each taking the page's options (`map.addProjectedImage`, `map.addPanoramas`) as
JSON, on either backend:

```sh
cargo run --release -p isard-native -- --center 2.3517,48.8567 --zoom 18.9 --pitch 62 --bearing 105 \
  --projected-image '{"image": "https://panoramax.openstreetmap.fr/derivates/e9/b0/1e/e3/0b13-4cfc-b518-584c97012e8b/sd.jpg",
  "camera": {"position": [2.351269, 48.856956], "height": 1.6, "direction": 119, "tilt": 26.5, "fov": 43, "range": 300}}'
```

`--video JSON` plays a video in the scene, taking `map.addVideo`'s options as JSON (the video and its `klv` metadata
each a URL or a file's path; a `camera` or `corners` as on the page), on either backend. Its frames come from the
`VideoDecode` port of `isard-system`: AVFoundation on Apple's systems; on Linux and Windows the option answers "videos
are not available on this OS yet" (GStreamer or FFmpeg, Media Foundation: to come). The map's clock drives the video
(the frame shown is the one at the map's time, the video looping), as Cesium's `VideoSynchronizer` does; a screenshot
shows its first frame. A video given by its URL is copied to the temporary folder, for the decoder reads a file, and
deleted when the application closes. The drone-video example's file, thrown from its metadata's cameras:

```sh
cargo run --release -p isard-native -- --center -104.851006,41.106802 --zoom 18 --pitch 50 --bearing 52.61 \
  --video '{"video": "https://cdn.jsdelivr.net/gh/graffkevin/isard-data@v5/drone/truck.mp4",
  "klv": "https://cdn.jsdelivr.net/gh/graffkevin/isard-data@v5/drone/truck.klv"}'
```

`--military JSON` draws points as their military symbols (APP-6, MIL-STD-2525), taking `addMilitarySymbols`' options
as JSON (`isard/military`), on either backend: `data` a GeoJSON feature collection or a file's path, `sidc` and each
field of `symbol` a MapLibre expression of a feature's properties where the page gives a function, `size`, `height`,
`overlap`. The provider is isard's own symbols (`isard_layers::defense::symbols::DrawnSymbols`), asked through the
same `defense::symbol_images::SymbolImages` as the page's milsymbol, its fields (a designation…) written round the
frame. The `military` example's units (`examples/shared/military.ts`), over its camera:

```sh
cargo run --release -p isard-native -- --basemap plan --center 4.35,49.11 --zoom 10.2 --pitch 35 --bearing 0 \
  --military '{"sidc": ["get", "sidc"], "symbol": {"uniqueDesignation": ["get", "name"]}, "size": 28,
  "data": {"type": "FeatureCollection", "features": [
  {"type": "Feature", "properties": {"sidc": "10031000151211000000", "name": "A/1"}, "geometry": {"type": "Point", "coordinates": [4.255, 49.06]}},
  {"type": "Feature", "properties": {"sidc": "SFGPUCA----F---", "name": "2"}, "geometry": {"type": "Point", "coordinates": [4.3, 49.045]}},
  {"type": "Feature", "properties": {"sidc": "10031000151303000000", "name": "B/3"}, "geometry": {"type": "Point", "coordinates": [4.36, 49.03]}},
  {"type": "Feature", "properties": {"sidc": "SFGPUCIM---E---", "name": "C/4"}, "geometry": {"type": "Point", "coordinates": [4.455, 49.065]}},
  {"type": "Feature", "properties": {"sidc": "10061000151211020000", "name": ""}, "geometry": {"type": "Point", "coordinates": [4.3, 49.2]}},
  {"type": "Feature", "properties": {"sidc": "SHGPUCA----E---", "name": ""}, "geometry": {"type": "Point", "coordinates": [4.43, 49.195]}}]}}'
```

`--tactical JSON` draws a plan's tactical graphics (`isard/military`), on either backend, taking `addTacticalGraphics`'
options (`width`, `fillOpacity`, `textSize`) and, under `graphics`, the graphics the page gives `tacticalGraphic` (a
list of `{"sidc", "points": [[lon, lat], …], "options": {"name", "echelon", "width"}}`, or a file's path holding one).
They are made by the same Rust as on the page (`isard_layers::defense::tactical`), merged, and drawn as the page's four
layers: the arrows filled, the current lines solid, the planned lines dashed, the labels (their glyphs fetched from
OpenFreeMap's fonts, as the SDK's). The `military` example's plan, with its units:

```sh
cargo run --release -p isard-native -- --basemap plan --center 4.35,49.11 --zoom 10.2 --pitch 35 --bearing 0 \
  --tactical '{"graphics": [
  {"sidc": "10032500181101000000", "points": [[4.36, 49.0], [4.355, 49.12], [4.37, 49.25]]},
  {"sidc": "GFGPGLP----KUSX", "points": [[4.18, 49.14], [4.35, 49.15], [4.52, 49.14]], "options": {"name": "BLUE"}},
  {"sidc": "10032500001514030000", "points": [[4.26, 49.075], [4.275, 49.13], [4.295, 49.18]], "options": {"name": "GOLD", "width": 2500}},
  {"sidc": "GFGPOLAGS------", "points": [[4.45, 49.08], [4.44, 49.175]], "options": {"width": 1800}},
  {"sidc": "10032500001517000000", "points": [[4.27, 49.19], [4.33, 49.19], [4.34, 49.215], [4.28, 49.22]], "options": {"name": "EAGLE"}},
  {"sidc": "GFGAGAA--------", "points": [[4.4, 49.015], [4.47, 49.015], [4.47, 49.045], [4.4, 49.045]], "options": {"name": "OAK"}}]}'
```

On macOS, `--backend metal` draws the map on Metal without wgpu (#528). The application is the same on both backends: one
map (`src/app/native_map.rs`, over `isard_layers::layered_map`'s `MapView`), with every option, the same layers and the
same gestures; only its device, its window's surface and its GPU times are each backend's own (`src/app/backend.rs`).

```sh
cargo run -p isard-native --release -- --backend metal --center 6.865,45.832 --zoom 12.5 --pitch 60 --bearing 30
```

On iOS the app draws on Metal only: `bun run native:ios` builds it for the simulator, installs it on the booted one
and launches it (`scripts/build/ios-app.ts`; one finger pans, two zoom and turn). A phone needs the app signed with an
Apple Developer account (#540): the simulator only so far.

### As a Mac application

```sh
bun run app:macos               # target/dist/isard.app and target/dist/isard-<version>.dmg
bun run app:macos --host-only   # this Mac's architecture alone: quicker, not universal
```

`scripts/build/macos-app.ts` builds the binary in release for Apple Silicon and Intel (`aarch64-apple-darwin`,
`x86_64-apple-darwin`, added to rustup when missing) and joins them with `lipo`; it makes the bundle
(`Contents/MacOS/isard-native`, `Contents/Info.plist` at the workspace's version, identifier `fr.ign.isard`, macOS
11 and later, `Contents/Resources/isard.icns` drawn from `docs/public/logo.svg`), signs it ad hoc, and puts it in a
disk image beside a link to Applications. The app needs nothing else: its tiles, glyphs and styles come over the
network, its cache is in `~/Library/Caches/isard-native` ([The cache](#the-cache)). It is made on demand, on a Mac, not by the CI: after a
release, `bun run app:macos --upload` attaches the dmg to the version's GitHub release.

It is not signed with a Developer ID nor notarized yet ([#540](https://github.com/IGNF/isard/issues/540)), so
macOS 14 and 15 refuse a copy downloaded at its first opening ("cannot be opened because Apple cannot check it"):

- right-click (or Control-click) the app in Applications → **Open**, then **Open** in the dialog; on macOS 15, where
  that dialog no longer offers to open it, open it once, then **System Settings → Privacy & Security → Open
  Anyway**, and confirm;
- or remove the quarantine the download put on it: `xattr -dr com.apple.quarantine /Applications/isard.app`.

macOS asks once; the app then opens as any other. A bundle built on this Mac carries no quarantine and opens
directly (`open target/dist/isard.app`).

### The cache

What the application downloads is kept in the platform's cache folder: `~/Library/Caches/isard-native` on a Mac,
`$XDG_CACHE_HOME/isard-native` or `~/.cache/isard-native` on Linux, `%LOCALAPPDATA%\isard-native` on Windows. It
follows the servers' HTTP headers, as a browser's cache does: past the lifetime its server gives it (an hour when the
server gives none and no date), a tile is asked again, answered in a few bytes when it did not change. Offline, a map
seen before is drawn from it. It holds 1 GB, past which the files used the longest ago are deleted; it may be deleted
at any time, even while the application runs. The files are named by a hash of their URL, in a
folder created for its user alone (on a Mac and Linux), but they hold what the servers sent: a style or a TileJSON may
contain URLs with their key. `--no-cache` asks the network for everything. The rules and their numbers:
`crates/systems/system/src/native/cache_rules.rs`.

## What it shows

Public data, no key:

- **the relief**: the IGN's RGE ALTI from the Géoplateforme's WMS, raised by the French geoid (the SDK's
  `terrain: { model: 'ign' }`);
- **a raster basemap**: the Géoplateforme's orthophotos (JPEG) or PLAN IGN (PNG), its blank tiles counted as none;
- **the buildings in 3D**: OpenFreeMap's vector tiles, Liberty's `building-3d` (its color, `render_height` over
  `render_min_height`), cut down to level 18 past the source's 14 as the SDK cuts them;
- **the sun of a summer evening** casting their shadows (N: the night, its blue tint, the labels light on dark);
- **the places named**: Liberty's place labels (cities, towns, villages, neighbourhoods; its fonts, sizes, colors and
  halos), OpenFreeMap's glyphs, placed and faded by the engine's symbol layer;
- on demand, **models** (`--model`), **point clouds** (`--pointcloud`), **trees, street lamps and furniture** (`--trees`,
  `--lamps`, `--furniture`), **wind** (`--wind` from a GRIB2 or NetCDF file, `--street-wind` round the buildings),
  **NITF images** (`--nitf`), photos, videos, panoramas and military symbols (above); `--help` lists them all;
- **3D Tiles** on demand (`--tiles3d URL`, again for more): a tileset loaded by the engine (`isard_layers::city::tiles3d::layer`:
  fetched through the application's network, decoded here, Draco, KTX2 and splats included), drawn the same on wgpu
  and on Metal (Lille's photomesh 0.00 % of the pixels apart):
  `cargo run -p isard-native --release -- --backend metal --center 3.0635,50.6366 --zoom 17 --pitch 55
  --tiles3d https://webimaging.lillemetropole.fr/externe/maillage/2020_mel_5cm/tileset.json`;
- the engine's defaults as a page's map has them: the globe, the sky, `maxPitch` 70.

## How it works

| | Where |
|---|---|
| options, `--screenshot` | `src/app.rs` |
| window, event loop, gestures | `src/app/event_loop.rs` (winit), `src/app/controls.rs` |
| what each backend does its own way: device, surface, GPU times | `src/app/backend.rs` |
| the map: its frame, its layers, the camera's gestures, picking | `src/app/native_map.rs` and its folder |
| the layers asked for in the command line | `src/app/open.rs`, `src/app/models.rs` (`--model`), `src/app/map.rs` (the sources) |
| requests: isard's native network (`isard_system::native::Network`: ureq, rustls, gzip, `https_proxy`, a [cache](#the-cache) on disk); the layers' on a pool of threads through the host's `Network` port, the vector tiles through the `Fetch` port (`isard_layers::xyz::download`, as the workers) | `src/app/network.rs` |
| images: JPEG and PNG decoded on threads, the `ImageDecode` port | `isard_system::native::images` (`set_images`) |
| vector layer: a basemap known by name (`maplibre_style::known_styles`, Liberty) and the style layers its options keep (`VectorsOptions`, as the SDK's `vectors({ layers, roofs })`: the buildings), drawn by the page's layer (`vector_tiles::layer::VectorTileLayer::of_style`, its first and deepest levels as there); the engine streams its tiles (reached on wgpu and Metal alike through `isard_layers::vector_tiles::loading::VectorTileLoading`) and its tasks (`vector_tiles::loading::VectorTileTasks`) hand them to threads (`isard_system::native::threads::Threads`) running the steps the page's workers run (`vector_tiles::task::download_and_run`), under the style the engine broadcast; the frame uploads what they give back within its budget | `src/app/vectors.rs` |
| labels: a second vector layer drawing none of the style's layers (`vectors.rs`'s `LABELS`, as the SDK's `labels()`), whose tiles bring the labels of all the style's symbol layers (`VectorTileLayer::with_labels`), joined by the engine into a symbol layer of their own (`isard_layers::labels::layer::join`) | `src/app/vectors.rs` |
| the profile | `src/app/profile.rs` |

It is a host, not a layer ([rule 2](../../docs/contribute/domain.md#2-the-crates-follow-the-layers)): it depends on
the crates of `crates/` (never on `bindings/` nor `isard-tools`), nothing depends on it, and what it would compute (a tile's
polygons cut, a name shaped, the tiles in view, where a style's floats lie) is in the crates of `crates/`, tested there. It keeps its
window, its requests, its sources and the choice of the style's layers it shows. Its layout is a crate's (`src/`, the unit
tests at the end of their module): `cargo test -p isard-native`.

Every answer wakes the event loop, which runs the engine's tasks (`run_tasks`) and asks for a frame; the engine asks
for frames itself while it loads or fades (`redraw`). A frame is drawn at most once per display refresh.

## Against the same map in Chrome

Measured on 2026-11-19 on an Apple M5 (macOS 26, a 1080p display at 75 Hz), 1280 × 800 device pixels, a quiet
machine, twice each: `isard-native --profile` against the same map as a page (the same view, sources, sun, building
layer and place labels, through the SDK) under `bun run profile <page> --headed` in Chrome's WebGPU. Medians, the
spread of the two runs:

| | native (Metal) | Chrome (WebGPU) |
|---|---|---|
| frames a second, every phase | 75 (the display's) | 75 (69 drawn while tilting) |
| frame interval p50 / p95 | 13.3–13.4 / 14.0–16.0 ms | 13.3 / 15.0–15.3 ms |
| GPU a frame (timestamps), panning and turning | 6.4–6.5 ms | 11.0–12.7 ms |
| main thread's CPU in `render` | 3.8–4.1 ms (3.4–3.6 untimed) | 0.5–1.4 ms |

Both keep the display's rate; the native frames' GPU time is about half the browser's, by part the buildings 2.7 ms
against 3.6, the shadows 2.6 against 4.2, the labels under 0.1 against 2.7. The timestamps are wgpu's on one side and
Dawn's on the other, both on Metal, and not yet explained part by part (the labels' gap most). The native
main thread does more: there it holds the whole of wgpu (its command recording, its resource tracking, the Metal
encoding: about half of its CPU time in `render` in a `sample` profile), which a browser splits between the page's
thread (the engine in WebAssembly and the WebGPU calls, which the 0.5–1.4 ms measure) and its GPU process (Dawn and
Metal, which they do not). The time a frame waits for the display's next image (`nextDrawable`) is not counted: CPU time,
not wall time.

## What is not native yet

On the web only ([#516](https://github.com/IGNF/isard/issues/516)):

- **the custom layers the page draws itself**, on its own `GPUDevice` (the layers described by their WGSL are drawn
  natively: `add_wgsl_layer`);
- **images fed from a canvas** (a photo, a video and panoramas are native: `--projected-image`, `--video`,
  `--panoramas`);
- **immersive sessions** (WebXR).

Not shown by this application, though the engine draws them natively: of Liberty's style, only its buildings (in 3D)
and its labels with their icons, over a raster basemap; its roads, water and land use are not drawn as geometry. The
SDK's generated roofs and the data of Bâtiments 3D are not offered either. No option sets a raster layer's settings, a
mask, the swipe or volumes: the picture tests draw them natively (`tests/scenes/wgpu_map.rs`).

## Its tests

The checks of a pull request run on Linux: the code for Apple's systems (the Metal backend, AVFoundation) is compiled and
tested on a Mac only, by `cargo test -p isard-native`. Run it before merging a change that reaches it.

`tests/wgpu.rs` draws the native scenes headless through the application's map (`NativeMap`) on wgpu and compares them with `data/pictures/`
(`ISARD_NATIVE_UPDATE=1` writes them); `tests/metal.rs` draws the same scenes on Metal without wgpu, held to the same
pictures; `tests/polar_caps.rs` the poles' images. The scenes are written once, in `tests/scenes/`. Without a GPU, they
say so and pass.
