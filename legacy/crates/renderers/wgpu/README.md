# isard-wgpu

isard's engine: WebGPU, or `wgpu`'s WebGL2 fallback where a browser has no WebGPU (the `webgl` feature, a module of
its own, much larger), compiled to WebAssembly. WebGPU is the renderer that counts: a limitation of the fallback alone
is acceptable (the custom layers are not drawn there). Built natively too, through Vulkan, Metal or DirectX 12
(`Engine::headless`: a frame drawn into a texture and read back, `tests/native.rs`; `Engine::windowed`: a window's
surface, the native application [`apps/native`](../../../../apps/native/)): what it asks of its host is behind ports
(`host`, the browser's in `host::web`, the native one in `host::native`, its `Decoder` answering later from the
host's threads), and a native host moves the camera through the same methods as the page (`pan`, `zoom_at`, `rotate`,
`camera_as_moved`, `ground_mercator`). What needs no GPU is in `legacy/crates/core`
(and the workers' modules), tested natively.

## A frame at a glance

```mermaid
flowchart TB
  camera["camera moved, tile arrived → redraw"] --> place
  place["Layer::place<br/>labels, top layer down"] --> prepare
  prepare["Layer::prepare<br/>select · load · write buffers"] --> offscreen
  subgraph gpu["one command encoder"]
    offscreen["Layer::offscreen<br/>heat map · EDL · splats' projection (compute)"] --> depths
    depths["scene depths<br/>from the sun, from the camera"] --> frame
    frame["the frame's pass (4× MSAA)<br/>backdrop → ground → layers → shadows → lights → labels"]
  end
  frame --> submit["submit, present"]
  pick["requestPick"] -.-> pickpass["picking pass → buffer → pollPick"]
```

| Built twice from one crate       | Module                 | Where                                                                                                                                                                                                                                                                                                 |
| -------------------------------- | ---------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `isard_webgpu`                   | `isard_webgpu_bg.wasm` | browsers with WebGPU: the renderer that counts                                                                                                                                                                                                                                                        |
| `isard_webgl2` (feature `webgl`) | `isard_webgl2_bg.wasm` | the others: much larger, without compute or custom layers                                                                                                                                                                                                                                             |
| natively                         | `libisard_wgpu`        | Vulkan, Metal, DirectX 12; the 3D Tiles and the models loaded through the application's network and image decoder, decoded as in the browser (Draco, KTX2, the features' colors and properties, the decoded tiles' cache); the point clouds (COPC, EPT, Potree) read by range requests through the application's network, their nodes decoded by decoding threads as the workers decode them; without the custom layers and the immersive sessions yet |

## Where things are

- One crate (`isard-wgpu`, `wgpu =30.0.1`) built twice in WebAssembly, `isard_webgpu` and `isard_webgl2` (feature
  `webgl`), and natively.
  - `host.rs` and `host/`: the ports, what the engine asks of its host (the clock and its tasks, the raster tiles'
    requests and their decoding, the application's loaders, the images copied into textures): the browser's (`web`),
    the native one (`native`, with `Engine::headless`); `js.rs` the JavaScript values the web adapter returns. The
    exports taking or returning JavaScript values are in `#[cfg(target_arch = "wasm32")]` blocks, the others plain
    methods natively.
  - `render/shaders.rs`: every WGSL module made there alone, from the core's sources (`isard_core::draw::shaders`,
    one source for every renderer), validated by naga in its tests as WebGPU and the WebGL2 fallback take them.
  - `engine.rs` and `engine/`: the engine, the camera, the settings, the frame loop, the sun's shadows (`scene`), the
    GPU timings; grouped by role: `picking` (`pick`, `surface`), `analysis` (`viewshed`, `sights`, `clip`), `media`
    (`images`, `projectors`, `quads`, `panorama`).
  - `render/`, three groups:
    - `layers/`, one module a kind of layer: `raster` (the sources' loading: requests, arrivals, the host's images copied, masks and caps, over the scene's
      tiles, `isard_scene::raster`; the stack's pass wrapping the
      scene's ground, `isard_scene::ground`, with its uploads, groups and passes), `ground` (ground layers), `features` (group 2: the per-feature tables; `lines`, `circles`,
      `fills`), `symbols` (the labels and the glyph and icon atlases), `extrusions` (buildings, colored by a
      network's values when linked: the scene's layer, `isard_scene::city::extrusions`), `vectors` (vector tiles drawn as
      geometry: the scene's layer, `isard_scene::cartography::vectors`, wrapped with wgpu's own passes: the pixels' colors over
      the relief, the lines sorted by their parts, the features' ids), `network` (its levels of detail, its halo as a heat map: `network/heat.rs`),
      `flow`, `tiles3d` (3D Tiles: `load`, `gpu` the uploads into the scene's meshes, `materials` the meshes' and
      points' pipelines, `draw` the frame's draws, listed by the scene's layer `isard_scene::city::tiles3d`, `kernels`
      the splats' sort and projection from the scene's dispatches (WebGPU and natively; the WebGL2 fallback's sort on
      the CPU in `splats`); the stand-in parents sorted by the stencil, `Stencil::Level`, `FramePass::own_stencil`), `models`
      (glTF models instanced, their textures uploaded by `tiles3d::gpu`), `points` (point clouds: quads, the Eye-Dome Lighting
      drawn off the frame then laid over it; `points/copc` the COPC layer), `shader` (the page's API over the scene's
      custom layer, `isard_scene::custom`, its material the core's `draw::custom`: the same layer natively), `custom` (the page's own drawing).
    - `passes/`, what is drawn once a frame around the layers: `backdrop` (the scene's, `isard_scene::backdrop`:
      space, the plane's sky, the globe's sphere, from their materials; the raster layers' polar caps over it),
      `effects` (post-processing), `depth_copy` (the pipeline of the camera's depth copied, `isard_scene::depth_copy`).
    - `shared/`, what the layers share: `view` (the view's uniforms, `isard_core::draw::view`, bound as group 0 of
      every pipeline), `overlay` (group 1 of the layers over the ground: their anchor, the horizon, the
      depth bias, the relief through a page table; its uniforms and page tables on the memory port, the tables
      `Gpu::grid`s sized by the extent; a raster source read through the core's `TilePool`, its pool bound by handle,
      `draw::gpu::Image`, kept by `render::draw::memory`, made by `Gpu::array` and written by `Gpu::write_array`, the
      host's images copied in by the engine), `draped`, `table` (the tables read with `textureLoad`), `grid`,
      `mips` (mipmaps drawn on the GPU), `inputs` (the ground layers' textures; their uniforms laid out by
      `isard_core::draw::inputs`).
  - `render::Shared` (`engine.shared`): the groups' layouts, the empty textures, the pipelines of each kind of layer,
    made once with its first layer.
  - `layer.rs`: `Layer::place` (labels), `Layer::prepare` (load, write buffers), `Layer::offscreen` (its own targets,
    before the frame's pass: the network's heat map) then `Layer::encode` (into the frame's pass); `Layer::forget` (a
    layer removed: the links to it). The frame is one pass, multisampled (4 samples, `antialias`), its samples and
    depth not kept past it. The stencil (`engine::FramePass`): a layer drawing each pixel once (translucent lines)
    takes a reference of its own (`stencil_reference`: no clear needed), a shadow volume asks for a clear stencil
    (`clear_stencil`: 0 drawn over the screen, `render::stencil_clear`, only if a reference was used since).
  - `render/draw.rs`: the draw lists' backend. A layer whose `prepare` makes a draw list (`isard_core::draw::DrawList`:
    draws of a material, their mesh and bindings by handle, their ranges, the passes it takes part in; `Layer::draws`)
    encodes nothing itself: `render::draw::encode` encodes its list in each pass (the defaults of `Layer::encode`,
    `encode_depth`, `encode_lights`, `encode_pick`), each material with its pipelines (`render::draw::Materials`,
    `draw/blocks.rs`), each handle resolved by the layer (`render::draw::Resources`, kept in a `Store`). The
    extrusions and the vector tiles' blocks are drawn so (#501): a vector layer encodes the part of its list of one
    sublayer at a time (`render::draw::encode_part`), between its fills and lines, its tiles' groups bound at the
    sublayer's dynamic offsets; the frame's passes, what each reads and writes, in `isard_core::draw::graph`, the frame
    walked from its order (`graph::ORDER`, `engine::frame::encode`: a node at a time). The nodes the scene describes
    come from its walk (`isard_scene::graph::walk`, as `isard-metal` draws them): the sun's map and the camera's depth
    into the graph's targets (`graph::Targets`), the frame's lists in their order, the night's lights. What the scene
    does not describe yet stands in its place as the backend's part (`isard_core::draw::Placeholder`: the relief's
    ground, a stack of rasters, a layer drawing through its hooks), the walk giving its place and its passes.
  - `render/draw/memory.rs`: the GPU's memory port (`isard_core::draw::gpu::Gpu`) on wgpu, in `Shared`: the buffers and
    tables the layers hold by handle (the feature tables, the extrusions' meshes, uniforms and anchors, a network's
    node values, the vector tiles' meshes, the ground's instances, a raster source's pool), looked
    up while a pass is encoded (nothing is made then: `Memory::objects` is borrowed), the groups binding them made and
    kept by `GroupKey`. What the layers gave back is freed at the start of a frame (`Engine::begin_frame`), by every
    way a frame is drawn (`render`, an immersive session's eyes): a way of drawing that skips it would keep every
    object given back.
  - `render/draw/groups.rs`: the groups of a draw made from their description (`isard_core::draw::Group`: its own
    uniforms, its slots' objects by number), as a layer on the core's `draw::Resources` gives them (`Bindings`, by
    material: the extrusions', the vector tiles', the ground's). The layer holds no wgpu group: another backend makes its
    own from the same description.
  - `render/draw/steps.rs`: a material's pipelines made from its description alone (`isard_core::draw::material`: its
    vertex buffers, faces, steps per pass, depth, stencil, blending), as `isard-metal` makes its own: the blocks', the
    vector tiles' and the ground's.
- The sun's shadows and the night (the scene's, `isard_scene::shadows`, drawn by `engine/scene.rs` with its targets;
  `scene.wgsl`): the solid scene's depth from the sun (a depth
  map read by comparison) and from the camera (its depth packed in a color, `view.wgsl`'s `fragment_depth`: the
  fallback reads no depth texture back) before the frame's pass (`Layer::encode_depth`, `render::depth_pipeline`; the
  3D Tiles' sun matrix in their uniforms); the darkening multiplied into the frame, then the lights
  (`Layer::encode_lights`: the buildings' and 3D Tiles' lit windows, the landmarks floodlit, the lit streets' glow, the
  models' glow; added on the very faces drawn, `@invariant` positions, their materials' `Lights` steps), then the labels
  (`Layer::above_shadows`, in their night colors).
- Picking (`engine/picking/pick.rs`): `requestPick` draws the picking pass at once (`Layer::encode_pick`, the layer's ordinal
  in the view's group, `pick_color`; a batch's or tile's first handle in its anchor, `pick_base`) and copies its
  pixels into a buffer; `pollPick(id)` answers once it is mapped. `map.pick` and `pickFeature` are Promises. Fills on
  the CPU (`Layer::pick_ground`). Pure parts in `isard_core::pick`.
- The decoding workers run the 3D Tiles module (`isard_tiles3d_bg.wasm`, `legacy/crates/tiles3d` with `module`), not the
  engine: the engine takes what they decode. The tiles' loading state (`isard_core::loading`) and vertices
  (`tiles3d::vertices`) are shared there too.
- In `legacy/crates/core`, shared with the workers' modules and tested natively, the base: the feature styles (`style`), the
  layers' anchor (`view::anchor`), the points of the circles (`mesh::points`), the line layers' pieces
  (`mesh::polylines`), the fills' picking and prisms
  (`mesh::shapes::pick`, `mesh::shapes::prisms`), the raster tiles' pool (`raster::cache`, `raster::data`), a 3D tile's drape rows
  (`raster::page::drape_rows`); and each trade's folder: the relief's altitudes (`relief`), the labels, their placement and fading (`cartography::symbols::Labels`:
  the engine uploads what it holds), the vector tiles' sublayers and patterns' origin
  (`cartography::vector_layer`), the extruded blocks (`city::extrusion`), the models' instances (`city::models`), the
  network's style, costs, default ramp and levels of detail (`networks`). The flows' field and particles are
  `isard_weather::flow`'s.
- What is under a point (`engine/picking/surface.rs`): the camera's depth of the solid scene copied every frame and read back
  a frame or two later (`surface`, the camera's pivot and grab), a probe looking down for `surfaceAt` and the floor a
  camera without relief settles on. The viewshed (`engine/analysis/viewshed.rs`), the panoramas (`engine/media/panorama.rs`), the
  custom layers (`render/layers/custom.rs`: the page draws with the engine's `GPUDevice` into the layer's targets), the GPU
  timings of the frames' parts (`engine/timing.rs`, read by `map.report()` and `bun run profile`).
- TypeScript: `engine-loader.ts` (`rendererKind`, the two modules), `map/engines.ts` (the engine made asynchronously).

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
- `pass`, `patch`, `class` and `from` are reserved words in WGSL too.
- A switch of a pipeline (textured or not) as an `override` constant: branching on it is uniform, the samples and
  derivatives may follow it.
- WebGPU has no `generateMipmap` (`render::shared::mips`); a compressed texture's first level must be a whole number of
  blocks, its copies of whole blocks (`physical_size`).
- `queue.write_buffer` goes through the page's transfer buffer to the GPU process: megabytes of it hold the main
  thread (`CommandBufferProxyImpl::WaitForToken` in a trace). A buffer's first content goes in at its creation
  (`create_buffer_init`, mapped: memory of its own).
- WebGL2 binds a uniform buffer by whole multiples of 16 bytes: a uniform struct's size must be one (the page's
  uniforms padded, `inputs`), else the pipeline is refused there alone.
- One WGSL file for two pipeline layouts (`extrusions.wgsl`: the extrusion layer's, the vector tiles' blocks): what
  only one binds comes in a function each layer prepends (`block_value`).

## Its place, and why

- **The renderer's layer, one crate.** The only crate that knows the GPU: replacing the renderer one day means
  rewriting this crate alone. One frame encodes every layer together on one device (shared shadows, picking, the
  order of the passes), so it is not cut into crates by trade; its `render/layers/*` already follow the trades, and
  will be grouped under their names once the draw lists cover them (#501).
- **What it uses.** Every pure crate: `isard-core`, `isard-geodesy`, `isard-weather` (the flow layers' particles), and
  `isard-tiles3d` and `isard-lidar` (natively with their decoders: Draco, KTX2, LAZ, Brotli). No pure crate depends on it (`scripts/lint/dependency-rule.ts`).
- **Cargo's layout.** `src/`: the code, its WGSL beside it, each module's unit tests inline at its end;
  `tests/native.rs`: a frame drawn natively, headless, compared with its pictures in `data/native/`.

The trades and the rules for the whole repository: [where the domain code lives](../../../../docs/contribute/domain.md).
