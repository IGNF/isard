# isard (the engine)

The WebAssembly core: the `Engine` the TypeScript package drives, its camera and frame loop, the ground (the raster
layers draped over the relief, the globe or the plane), every layer drawn over it, picking, viewsheds, panoramas.
Rendering only happens on demand: an idle map costs nothing.

Built twice by `scripts/build.ts`: without its `tiles3d` feature as `isard_core_bg.wasm` (every map loads it first),
with it as `isard_bg.wasm` (3D Tiles, models, point clouds, panoramas; the map moves onto it when one is added).

| Module | |
|---|---|
| `engine` | the `Engine` exported to JavaScript: its layers and what it reads of the view; its methods by concern in `engine/`: `camera` (the camera and its gestures), `settings`, `frame` (the frame loop), `pick` (picking), `surface` (the surface under a point), `shadows` (the sun's shadows and the night), `viewshed`, `panorama` |
| `layer` | the `Layer` trait of what is drawn over the ground (and the naming of its drawing), the `Frame` it gets |
| `js` | JavaScript values built for the page, the requests' headers, the console's warnings and errors |
| `render/raster` | the raster pool and the ground pass: tiles cached in texture arrays, the relief, stand-ins while tiles load |
| `render/features` | lines, circles and fills (shadow volumes over the relief), their per-feature styles in textures |
| `render/vectors` | vector tiles drawn as geometry, style layer by style layer across the tiles |
| `render/extrusions`, `render/network`, `render/symbols` | buildings, networks recolored by values, labels and icons |
| `render/tiles3d`, `render/models`, `render/points` | 3D Tiles, glTF models (instanced), point clouds (feature `tiles3d`) |
| `render/ground`, `render/custom` | the application's GLSL over the ground, the page's own WebGL (three.js…) |
| `render/backdrop`, `render/drape`, `render/overlay`, `render/gl` | the sky and the globe's base, the relief under draped layers, what the layers over the ground share, WebGL helpers |
| `worker` | the entry points of the decoding workers (feature `tiles3d`) |

The crate also compiles natively, for the tests of its logic: what needs the browser is behind
`cfg(target_arch = "wasm32")` in `render::gl`. `cargo test -p isard` and `cargo test -p isard --no-default-features`
run both builds; `cargo bench -p isard` measures the raster cache.

A new layer: a module in `render/` implementing `layer::Layer`, its `Engine` methods exported with `#[wasm_bindgen]`
next to it, its pure geometry in `geo` when it needs no WebGL. The `///` comments of exported methods become the JSDoc
of the bindings (their size is budgeted).
