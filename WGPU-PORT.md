# Porting the engine to wgpu (#146): working notes

Temporary, on `wgpu-engine` only: this file is deleted before the branch is merged into `main` (the switch to 2.0).
The plan and each step's report are in issue #146.

## Resuming

```sh
git fetch && git checkout wgpu-engine && git pull
bun install
rustup target add wasm32-unknown-unknown   # if missing
bun run build                              # builds isard_webgpu and isard_webgl2 too
bun run port basic relief flood globe      # where the port stands
```

`bun run test:visual` runs headless Chrome on SwiftShader: no WebGPU there, the visual tests check the WebGL2 fallback
only; WebGPU is checked by hand with `bun run port` (`--query`, `--size` as a visual test's). `bun run port <examples>`
opens each example on WebGPU, then on the WebGL2 fallback (WebGPU hidden from the page),
and prints the page's errors and the WebGL2 engine's methods not ported yet (`window.__isardMissing`); screenshots in
`port-<example>-<renderer>.png` (ignored by git). Options: `--renderer=webgpu|webgl2`, `--camera='{"zoom":1.5}'`,
`--wait=ms`; on Linux `CHROME_PATH=…` and `--angle=vulkan` (headless on the GPU), `https_proxy` behind a proxy.

## Where things are

- `crates/engine-wgpu` (crate `isard-wgpu`, `wgpu =30.0.1`, wasm32 only): one crate built twice, `isard_webgpu` and
  `isard_webgl2` (feature `webgl`). Same exports as `crates/engine`, ported one by one.
  - `engine.rs` and `engine/`: the engine, the camera, the settings, the frame loop.
  - `render/`: `backdrop` (sky, globe), `raster` (pools, the stack's pass, `vertex.wgsl` shared by the ground's
    pipelines), `ground` (ground layers), `view` (the view's uniforms, group 0 of every pipeline), `grid`,
    `overlay` (group 1 of the layers over the ground: their anchor, the horizon, the depth bias, the relief through a
    page table), `features` (group 2: the per-feature tables; `lines`, `circles`, `fills`), `table` (the tables read
    with `textureLoad`), `symbols` (the labels and the glyph and icon atlases), `extrusions` (buildings, colored by a
    network's values when linked), `vectors` (vector tiles drawn as geometry: per sublayer a slot of uniforms, bound
    with dynamic offsets), `network` (its levels of detail, its halo as a heat map: `network/heat.rs`), `flow`,
    `tiles3d` (3D Tiles: `load`, `gpu` the uploads, `draw` the pipelines and the frame's draws, a slot of uniforms a
    tile; the stand-in parents sorted by the stencil, `FramePass::own_stencil`), `mips` (mipmaps drawn on the GPU),
    `models` (glTF models instanced, their meshes uploaded by `tiles3d::gpu`), `points` (point clouds: quads, the
    Eye-Dome Lighting drawn off the frame then laid over it; `points/copc` the COPC layer).
  - `render::Shared` (`engine.shared`): the groups' layouts, the empty textures, the pipelines of each kind of layer,
    made once with its first layer.
  - `layer.rs`: `Layer::place` (labels), `Layer::prepare` (load, write buffers), `Layer::offscreen` (its own targets,
    before the frame's pass: the network's heat map) then `Layer::encode` (into the frame's pass); `Layer::forget` (a
    layer removed: the links to it). The frame is one pass, multisampled (4 samples, `antialias`), its samples and
    depth not kept past it. The stencil (`engine::FramePass`): a layer drawing each pixel once (translucent lines)
    takes a reference of its own (`stencil_reference`: no clear needed), a shadow volume asks for a clear stencil
    (`clear_stencil`: 0 drawn over the screen, `render::stencil_clear`, only if a reference was used since).
- The sun's shadows and the night (`engine/scene.rs`, `scene.wgsl`): the solid scene's depth from the sun (a depth
  map read by comparison) and from the camera (its depth packed in a color, `view.wgsl`'s `fragment_depth`: the
  fallback reads no depth texture back) before the frame's pass (`Layer::encode_depth`, `render::depth_pipeline`; the
  3D Tiles' sun matrix in their uniforms); the darkening multiplied into the frame, then the lights
  (`Layer::encode_lights`: the buildings' and 3D Tiles' lit windows, the landmarks floodlit, the lit streets' glow, the
  models' glow; added on the very faces drawn, `@invariant` positions, `render::lights_depth`), then the labels
  (`Layer::above_shadows`, in their night colors).
- Picking (`engine/pick.rs`): `requestPick` draws the picking pass at once (`Layer::encode_pick`, the layer's ordinal
  in the view's group, `pick_color`; a batch's or tile's first handle in its anchor, `pick_base`) and copies its
  pixels into a buffer; `pollPick(id)` answers once it is mapped. `map.pick` and `pickFeature` are Promises. Fills on
  the CPU (`Layer::pick_ground`). Pure parts in `geo::pick`.
- The decoding workers run the 3D Tiles module (`isard_tiles3d_bg.wasm`, `crates/tiles3d` with `module`), not an
  engine's: both engines take what they decode. The tiles' loading state (`tiles3d::state`) and vertices
  (`tiles3d::vertices`) are shared there too.
- Shared by both engines in `crates/geo`: the raster tiles' bookkeeping (`raster::cache`, `raster::data`), the feature
  styles (`style`), the layers' anchor (`view::anchor`), the points of the circles (`mesh::points`), the line layers'
  pieces (`mesh::vector_tiles::line_layer`), the fills' picking and prisms (`mesh::shapes::pick`), the labels, their
  placement and fading (`symbols::Labels`: the engines upload what it holds), the vector tiles' sublayers, prisms
  and patterns' origin (`mesh::vector_layer`), the network's style, costs, default ramp and levels of detail
  (`mesh::network`), the flows' field and particles (`flow`), the models' instances (`models`), a 3D tile's drape rows
  (`view::page::drape_rows`).
- TypeScript: `engine-loader.ts` (`rendererKind`, the two modules), `map/engines.ts` (`createAsync`; the `porting` proxy
  lists the missing methods), `src/engine-type.ts` (the map typed with both engines' methods while porting).

## Done

TS wiring, camera and interactions, settings, sky and globe, raster layers and relief, layers, ground layers in WGSL
(the `relief` and `flood` examples, the ground page). Vector layers: lines (dashes, translucent through the stencil, in
space), circles (facing the screen or on the ground), fills (flat, shadow volumes over the relief), their styles,
values, masks, ramps and layer styles. Symbols: labels (curved texts, icons), their placement against the shared
collision grid (`Layer::place`, from the top layer down) and fading, the glyph and icon atlases. Extrusions: blocks,
their facades by day, translucent in two passes. Vector tiles: fills (patterns, translation, shadow volumes), lines
(joins, offsets, blur, patterns), circles, blocks. Network: the lines (values per pixel, contours, fade), the halo as
a heat map (flat; drawn directly in relief or without half-float targets), levels of detail (its lines simplified at
zooms 11, 9…, a level kept where it halves the segments), the extrusions colored by its values. Flows: the particles
(`geo::flow`, shared) and their trails, on the globe and the relief. 3D Tiles: meshes (textured, mipmapped; KTX2
compressed where the device has the format), the stand-in parents through the stencil, the untextured faces lit, their
facades, the features' colors, a raster draped on the roofs or every face, the points (`.pnts`, quads); the decoding
workers on the 3D Tiles module. Checked by hand (`tiles3d` is an opt-in test without a baseline): the Lille photomesh
at 120 fps on the Mac (0.4 ms of CPU a frame), the Cesium samples (features colored by height, facades, a drape,
points), the same on WebGL2. Models: instanced, on the relief, textured or lit (`geo::models`, shared); `models`
passes its visual test, `trees` differs by the edges' antialiasing (12.6 %: thousands of small trees far away). Point
clouds: COPC by range requests (the style, the requests' rate, the nodes' grids in `pointcloud::stream`, shared), their
points as quads, Eye-Dome Lighting (the depth packed in a color target: the fallback cannot read a depth texture);
`pointcloud` passes its visual test. `basic`, `globe`,
`relief`, `lambert93`, `mars`, `moon`, `vector`, `vector-geometry`, `vector-relief`, `network`,
`wind`, `wind-france`, `buildings` pass their visual tests. Multisampled (4 samples), `mall` (0.9 %) and `trees`
(6 %) differ by their edges' samples only; `geojson` because its baseline is behind `main` (two curved labels "La
Marne" that `main` draws too). The sun's shadows, the night and its lights: `smithsonian` passes. The labels hidden
behind the buildings (`occluded`: the camera's depth of the solid scene drawn whenever a layer asks for it,
`Layer::wants_scene_depth`, read at five pixels round the anchor): `vector-3d` passes, `wind-streets` differs by its
particles only (0.6 %); `vector-night` passes. The swipe (`setSwipe`): the rasters in their columns, the other layers and their lights
under a scissor; `swipe` checked on WebGPU (no baseline).
What is under a screen point (`surface`, `map.pickSurface`, the camera's pivot and grab): the camera's depth of the
solid scene, drawn whenever a layer stands on the ground (`Layer::solid`), copied at every frame one pixel in 4 CSS
pixels and read back a frame or two later (`engine::surface`): the last copy answers at once (decided: no Promise). What
stands at a position (`surfaceAt`) and the floor a camera without relief settles on (the meshes' streets under the
center): a probe looking down drawn after the frame, one at a time, read back a frame or two later, its answer kept
and measured again every 250 ms at most (the 3D Tiles keep their anchor's frame in the local frame, which a view other
than the camera's multiplies by its own: `off_camera()`);
`swipe-mesh` checked on WebGPU. The viewshed (`setViewshed`): each observer's cube drawn
into six layers of depths in colors (`fragment_depth`), the face chosen and the point projected with its matrix, four
texels compared by hand (no comparison sampler: on the fallback a depth array sampled by comparison is a
`GL_INVALID_OPERATION`); the observers' comparisons by maximum into an accumulation, the tint and the cones' outline
at the end of the frame (`geo::viewshed` shared with the WebGL2 engine). `viewshed` and `viewshed-mesh` as `main`'s on
WebGPU (no baselines); on the fallback `viewshed` too, but the 3D Tiles are missing from the cube (`viewshed-mesh` all
seen), the probe drawing them right: not found, left (WebGPU first). The panoramas (`setPanorama`): a pass over the
screen sampling the cameras' images (a layer each, copied from the `ImageBitmap`s the engine takes and closes once
the frame is submitted, `Engine::copied_images`; the page no longer closes them), before the viewshed (`geo::panorama`
shared). `panoramas` and `panoramax-360` checked on WebGPU; on the fallback `panoramas` too, `panoramax-360` black
(no error): left. The vector tiles' fill patterns over the relief: the
relief's ground alone drawn from the camera when a layer asks for it (`Layer::wants_ground_depth`, a flat view), a
prism's face taking the pattern at the ground under its pixel (the Liberty style's pedestrian areas as `main`'s). The vector tiles' block patterns (`fill-extrusion-pattern`): on the roofs as
on the ground, on the walls along them and up (`block_pattern_texel` prepended to `extrusions.wgsl`); a pattern set
on `vector-3d`'s buildings as `main`'s. The picking's rest: the relief's depth first in the picking pass (its color
left: the hills hide what lies behind them); the point clouds' points (a handle each, after their node's first), the
picked point's vertex read back before `pollPick` answers (`Layer::pick_bytes`, `Layer::describe_pick`), which
`pointCloudPoint` then gives at once (its API unchanged); `pointcloud`'s points picked on WebGPU and the fallback. The quality
(`setQuality`: the pixel ratio, the shadows, the 3D Tiles' error, the vector tiles' reach) goes through methods
ported: checked on `vector-3d` from low to high. Every example swept on WebGPU (`bun run port`): no method missing;
`threejs` waits for the custom layers, the Bâtiments 3D server refuses `localhost` (CORS). The WebGL2 engine's
way to 3D Tiles gone from the page: one engine, made asynchronously (`MapEngines`), no upgrade nor preload, no
`needsFullEngine`; the options `tiles3d`, `wasmUrl`, `coreWasmUrl` removed (CHANGELOG), the examples and guides with
them; the atlases' size from the engine (`maxTextureSize`). Custom layers (`render::custom`): the engine's encoding so far
submitted, the layer's color cleared and its depth filled from the scene's (`depth32float`, copyable into a library's
target), the page's callback encoding and submitting into them (`device`, `color`, `depth`), laid over the frame
(premultiplied); `customMatrix` in WebGPU's clip depth. `threejs` on three's WebGPU renderer as `main`'s, the buildings
hiding what passes behind them; on the fallback an empty layer (`Absent`), yet the page logs "WebGL: too many errors"
from no call of the page's context (a worker's?): left.

GPU timings (`PROFILE=1 bun run build`, `bun run profile --parts`): a pass a part, timestamps at their ends. On the Mac
the passes overlap and each loads and stores the samples: the parts add up to more than the frame, to compare from a
move to another, not to the frame. `--before='…'` runs code on the page's map first (a layer removed, the sun off).
`vector-3d`'s zoom out at 70 fps on the native screen is no regression: `main`'s engine measures 69–74 there too
(62–82 zooming in, 89–99 here). It is bound by the pixels (115 fps at 640×400), and by the outlines of the style's
`building` fill (zooms 13–14) above all: 116 fps without them. The large tiles' blocks a part a frame through
`write_buffer` filled the page's transfer buffer (`WaitForToken`, 0.35–0.47 s of the 2 s zoom out, 18–26 long tasks);
whole at creation (mapped), none and 2–3.

## Next

1. The network's culling on the GPU
   (`prototypes/wgpu-network` on branch `wgpu-prototype`: storage buffers, WebGPU only) if it still pays: measured on
   the Mac, the levels of detail alone keep the zoom out of a region at 95 fps (52 without), the halo as a heat map no
   faster there than drawn directly (the prototype's gain was on an Intel UHD).
2. The switch: every visual test passing (on WebGPU too: SwiftShader's WebGPU adapter, or a machine's GPU), the
   profiler checked; remove `crates/engine`, `src/engine-type.ts`, the
   `porting` proxy and this file; `uploadVectorTile` and the
   vector layer's uploads a part at a time (`VectorLayer.flush`: the engine on wgpu uploads a tile's blocks whole); size budgets for the new
   modules in `scripts/size.ts`; the new modules (`isard_webgpu_bg.wasm`, `isard_webgl2_bg.wasm`,
   `isard_tiles3d_bg.wasm`) in `vite.js` and the package's exports, the old ones out (`isard_bg.wasm`, `isard_core_bg.wasm`,
   their bindings); `docs/architecture.md`'s modules; `cargo clippy -p isard-tiles3d
   --target wasm32-unknown-unknown --features module` in the root `package.json`'s `lint` (the user's file).

## Decided

- No period with both engines published: the page uses the new engine on this branch; `main` keeps the WebGL2 one.
- Ground layers in WGSL (breaking, for 2.0): `fn ground(offset: vec2f) -> vec4f`, uniforms declared with their
  types and read as `u.<name>`, textures by name, `isard_linear` / `isard_nearest`.
- Custom layers: drawn by the page with the engine's `GPUDevice` into the layer's targets (a color, the scene's depth
  in '3d'), laid over the frame at the layer's place; none on the WebGL2 fallback (a warning).

## Pitfalls met

- The WebGL2 fallback guesses a texture array's kind from its layers: one makes a 2D texture, a square multiple of 6
  a cube array. Use `render::array_layers`.
- A copy from an `ImageBitmap` runs at submit: close the bitmaps after it (`RasterSource::release`).
- A buffer written during a frame holds its last content for every draw of the frame: record the draws, write the
  buffers once, then encode.
- A pass with a depth attachment needs every pipeline to declare it (`render::no_depth`).
- WGSL wants derivatives (`fwidth`, `textureSample`) before any branch that depends on the pixel; `patch` is a
  reserved word.
- WGSL errors come as GPU errors: reported in the console (`on_uncaptured_error`, error scopes), never a panic.
- Unit tests: the WebGL2 engine with 3D Tiles loaded later is unreachable on this branch; its tests are rewritten for
  the engine on wgpu.
- WebGL2 binds a buffer as vertices or as indices, never both: one usage per buffer. Its misuses come as console
  warnings (`WebGL: INVALID_OPERATION…`), which `bun run port` reports.
- No `first_instance` on WebGL2: a range of instances is drawn from a slice of its buffer (`set_vertex_buffer`).
- A pass cannot clear its stencil midway: a triangle over the screen draws 0 into it. Beginning the pass again
  instead would store and load every sample of a multisampled frame.
- Clip depth from 0 to 1: WebGL's depth bias `2 × near × fraction` is `near × fraction` here.
- naga's GLSL takes every depth texture for a comparison one: on the fallback a depth texture is read by comparison
  only (`textureSampleCompare`, in uniform control flow: no `Level` form there); a depth to read back goes in a
  color.
- WGSL wants `textureSample` and `fwidth` in uniform control flow: a fragment input (flat or not) is not uniform, so
  every sample and derivative comes first, then the branches (`symbols.wgsl`, `extrusions.wgsl`).
- WebGPU is the main renderer; a WebGL2-only limitation is acceptable, noted here.
- `pass`, `patch`, `class` and `from` are reserved words in WGSL too.
- A switch of a pipeline (textured or not) as an `override` constant: branching on it is uniform, the samples and
  derivatives may follow it.
- WebGPU has no `generateMipmap` (`render::mips`); a compressed texture's first level must be a whole number of
  blocks, its copies of whole blocks (`physical_size`).
- `queue.write_buffer` goes through the page's transfer buffer to the GPU process: megabytes of it hold the main
  thread (`CommandBufferProxyImpl::WaitForToken` in a trace). A buffer's first content goes in at its creation
  (`create_buffer_init`, mapped: memory of its own).
- One WGSL file for two pipeline layouts (`extrusions.wgsl`: the extrusion layer's, the vector tiles' blocks): what
  only one binds comes in a function each layer prepends (`block_value`).
