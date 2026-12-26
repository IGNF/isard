# isard-wgpu

isard's engine on WebGPU, compiled to WebAssembly (`isard_webgpu_bg.wasm`). Built natively too, through Vulkan, Metal
or DirectX 12 (`libisard_wgpu`; `Engine::headless`: a frame drawn into a texture and read back, `apps/native/tests/wgpu.rs`; `Engine::windowed`: a window's
surface, the native application [`apps/native`](../../../../apps/native/)): what it asks of its host is behind ports
(`host`, the browser's in `host::web`, the native one in `host::native`, its `Images` (`isard_system::native::images`) answering later from the
host's threads), and a native host moves the camera through the same methods as the page (`pan`, `zoom_at`, `rotate`,
`camera_as_moved`, `ground_mercator`). What needs no GPU is in `crates/domain/layers`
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

## Where things are

- One crate (`isard-wgpu`, `wgpu =30.0.2`) built in WebAssembly (`isard_webgpu`) and natively. Natively, the 3D Tiles
  and the models are loaded through the application's network and image decoder, decoded as in the browser (Draco,
  KTX2, the features' colors and properties, the decoded tiles' cache); the point clouds (COPC, EPT, Potree) read by
  range requests through the application's network, their nodes decoded by decoding threads as the workers decode
  them; without the custom layers and the immersive sessions yet.
  - `host.rs` and `host/`: the ports, what the engine asks of its host (the clock and its tasks, the raster tiles'
    requests and their decoding, the application's loaders, the images copied into textures): the browser's (`web`),
    the native one (`native`, with `Engine::headless`); `js.rs` the JavaScript values the web adapter returns. The
    exports taking or returning JavaScript values are in `#[cfg(target_arch = "wasm32")]` blocks, the others plain
    methods natively.
  - `render/shaders.rs`: every WGSL module made there alone, from the graphic engine's sources (`isard_graphic_engine::shaders`,
    one source for every renderer), validated by naga in its tests as WebGPU takes them.
  - `engine.rs` and `engine/`: the engine, the camera, the settings, the frame loop, the sun's shadows (`scene`), the
    GPU timings; grouped by role: `picking` (`pick`, `surface`), `analysis` (`viewshed`, `sights`, `clip`), `media`
    (`images`, `projectors`, `quads`, `panorama`).
  - `render/`, three groups:
    - `layers/`, one module a kind of layer: `raster` (the sources' loading: requests, arrivals, the host's images copied, masks and caps, over the scene's
      tiles, `isard_layers::xyz::tiles`; the ground's groups for the ground layers,
      over the graphic engine's ground, `isard_graphic_engine::renderer::ground`), `ground` (ground layers), `features` (group 2: the per-feature tables; `lines`, `circles`,
      `fills`), `symbols` (the labels and the glyph and icon atlases), `extrusions` (buildings, colored by a
      network's values when linked: the target's layer, `isard_layers::city::extrusion::layer`), `vectors` (vector tiles drawn as
      geometry: the scene's layer, `isard_layers::vector_tiles::drawn`, wrapped with wgpu's own passes: the features' ids), `network` (its levels of detail, its halo as a heat map: `network/heat.rs`),
      `flow`, `tiles3d` (3D Tiles: `backend` and `gpu` the uploads into the graphic engine's meshes; the frame's draws,
      the stand-in parents sorted by the stencil (`Stencil::Level`) and the splats' sort and projection are the graphic
      engine's, `isard_graphic_engine::renderer::{tiles3d, splats}`, its dispatches walked by the renderer), `models`
      (glTF models instanced, their textures uploaded by `tiles3d::gpu`), `points` (point clouds: quads, the Eye-Dome Lighting
      drawn off the frame then laid over it; `points/copc` the COPC layer), `shader` (the page's API over the scene's
      custom layer, `isard_layers::custom`, its material the renderer's `isard_graphic_engine::renderer::custom`: the same layer natively), `custom` (the page's own drawing).
    - `passes/`, what is drawn once a frame around the layers: `backdrop` (the layers', `isard_layers::backdrop`:
      space, the plane's sky, the globe's sphere, from their materials; the raster layers' polar caps over it),
      `effects` (post-processing), `depth_copy` (the pipeline of the camera's depth copied, `isard_graphic_engine::renderer::depth_copy`).
    - `shared/`, what the layers share: `view` (the view's uniforms, `isard_graphic_engine::renderer::view`, bound as group 0 of
      every pipeline), `overlay` (group 1 of the layers over the ground: their anchor, the horizon, the
      depth bias, the relief through a page table, `isard_graphic_engine::renderer::overlay`; its uniforms and page tables on the memory port, the tables
      `Gpu::grid`s sized by the extent; a raster source read through its pages (`isard_graphic_engine::renderer::pages::SourcePages`), its pool bound by handle,
      `isard_rhi::memory::Image`, kept by `isard_rhi::wgpu::memory`, made by `Gpu::array` and written by
      `Gpu::write_array`, the host's images copied in by the engine: `Gpu::copy_image`), `draped`, `grid`, `inputs` (the ground layers' textures; their uniforms laid out by
      `isard_graphic_engine::shaders::inputs`).
  - `render::Shared` (`engine.shared`): the groups' layouts of the passes written by hand, the empty textures, the
    draw lists' pipelines (`backend`, `pipelines`).
  - `layer.rs`: the map holds the layers of `isard-layers` themselves (`isard_map::map::layer::Layer`: `update`, then
    `stages`, `list`, `dispatches`), drawn by the renderer; `OwnLayer` is what the engine still draws through wgpu
    itself (the page's own WebGPU layers, a ground layer's WGSL), found by its type (`own`, `own_mut`) and drawn at
    its place in the frame's pass (`engine/frame.rs OwnDraws`). The frame is one pass, multisampled (4 samples,
    `antialias`), its samples and depth not kept past it; the stencil is kept between its layers as the renderer
    prepares it (`isard_graphic_engine::renderer::encode::StencilUse`).
  - `render/draw.rs`: the draw lists on wgpu. A layer whose `prepare` makes a draw list (`isard_graphic_engine::renderer::draw::DrawList`:
    draws of a material, their mesh and bindings by handle, their ranges, the passes it takes part in; `Layer::draws`)
    encodes nothing itself: `render::draw::encode` encodes its list in each pass (the defaults of `Layer::encode`,
    `encode_depth`, `encode_lights`, `encode_pick`) through the renderer (`isard_graphic_engine::renderer::encode`, as
    on Metal), each material's pipelines made on wgpu the first time it is drawn in a pass
    (`isard_rhi::wgpu::encode::WgpuPipelines`, its groups' layouts read from its WGSL), each group made from its
    description (`isard_rhi::memory::Group`), its uniforms at the draw's dynamic offset (a vector style's sublayers);
    the frame's passes, what each reads and writes, in `isard_graphic_engine::renderer::graph`, the frame
    walked from its order (`graph::ORDER`, `engine::frame::encode`: a node at a time). The nodes the scene describes
    come from its walk (`isard_graphic_engine::renderer::frame::walk`, as Metal draws them): the sun's map and the camera's depth
    into the graph's targets (`isard_graphic_engine::renderer::frame::Targets`), the frame's lists in their order, the night's lights. What the scene
    does not describe yet stands in its place as the backend's part (`isard_graphic_engine::renderer::draw::Placeholder`: the relief's
    ground, a stack of rasters, a layer drawing through its hooks), the walk giving its place and its passes.
  - The GPU's memory port on wgpu is `isard-rhi`'s (`isard_rhi::wgpu::memory::Memory`, in `Shared`): the buffers and
    tables the layers hold by handle, looked up while a pass is encoded, the groups binding them made and kept by
    `GroupKey`. What the layers gave back is freed by every way a frame is drawn (`Engine::release_freed`): after
    the page's draw (the purge of the renderer's frame, `isard_graphic_engine::renderer::frame`), before an immersive
    session's eyes; a way of drawing that skips it would keep every object given back. The device and the frame's target are `isard_rhi::wgpu::device::Device`.
  - `render/draw.rs`: a draw list encoded into a pass through the renderer's walk (`isard_graphic_engine::renderer::encode`),
    the one Metal takes: each material's pipelines made from its description and its module's declared resources
    (`isard_rhi::wgpu::encode::WgpuPipelines`), the groups of a draw made from their description
    (`isard_rhi::memory::Group`) with layouts read from the WGSL (`isard_graphic_engine::shaders::reflected`). The layer
    holds no wgpu group or pipeline: another backend makes its own from the same description.
- The sun's shadows and the night (the renderer's, `isard_graphic_engine::renderer::shadows`, drawn by `engine/scene.rs` with its targets;
  `scene.wgsl`): the solid scene's depth from the sun (a depth
  map read by comparison) and from the camera (its depth packed in a color, `view.wgsl`'s `fragment_depth`) before the
  frame's pass (`Layer::encode_depth`, `render::depth_pipeline`; the
  3D Tiles' sun matrix in their uniforms); the darkening multiplied into the frame, then the lights
  (`Layer::encode_lights`: the buildings' and 3D Tiles' lit windows, the landmarks floodlit, the lit streets' glow, the
  models' glow; added on the very faces drawn, `@invariant` positions, their materials' `Lights` steps), then the labels
  (`Layer::above_shadows`, in their night colors).
- Picking (`engine/picking/pick.rs`): `requestPick` draws the picking pass at once (`Layer::encode_pick`, the layer's ordinal
  in the view's group, `pick_color`; a batch's or tile's first handle in its anchor, `pick_base`) and copies its
  pixels into a buffer; `pollPick(id)` answers once it is mapped. `map.pick` and `pickFeature` are Promises. Fills on
  the CPU (`Layer::pick_ground`). Pure parts in `isard_graphic_engine::renderer::picking`.
- The decoding workers run the 3D Tiles module (`isard_tiles3d_bg.wasm`, `bindings/tiles3d` over `isard-layers`' `city::tiles3d::task`), not the
  engine: the engine takes what they decode. The tiles' loading state (`isard_graphic_engine::streaming::budgets`) and vertices
  (`isard_graphic_engine::renderer::meshes::vertices::points`) are shared there too.
- In `crates/domain/layers`, shared with the workers' modules and tested natively, the base: the line layers' pieces
  (`mesh::polylines`); the layers' anchor is `isard_graphic_engine::renderer::overlay`, the fills' prisms
  (`isard_graphic_engine::scene::prisms`; their picking in `isard_graphic_engine::scene::shapes`), the raster tiles' pool and a 3D tile's drape rows are
  `isard_graphic_engine::renderer::pages`, the relief's altitudes `isard_layers::relief`; and each trade's folder: the labels, their placement and fading (`isard_layers::labels::placement::Labels`:
  the engine uploads what it holds), the vector tiles' sublayers' translation and patterns' origin
  (`isard_graphic_engine::scene::sublayers`), the extruded blocks (`city::extrusion`), the
  network's style, costs, default ramp and levels of detail (`networks`). The flows' field, particles and trails are
  `isard_graphic_engine`'s (`scene::flow`, `renderer::flow`), their layer `isard_layers::fields::layer`.
- What is under a point (`engine/picking/surface.rs`): the camera's depth of the solid scene copied every frame and read back
  a frame or two later (`surface`, the camera's pivot and grab), a probe looking down for `surfaceAt` and the floor a
  camera without relief settles on. The viewshed (`engine/visibility.rs`, its state and passes `isard_analysis::visibility::viewshed::drawn`), the panoramas, projectors and quads the page sets (`engine/imagery.rs`,
  drawn by `isard_graphic_engine::renderer::projections`), the
  custom layers (`render/layers/custom.rs`: the page draws with the engine's `GPUDevice` into the layer's targets), the GPU
  timings of the frames' parts (`engine/timing.rs`, read by `map.report()` and `bun run profile`).
- TypeScript: `engine-loader.ts` (the module loaded once), `map/engines.ts` (the engine made asynchronously).

## Pitfalls met

- A texture of one layer is viewed as a 2D texture, which an array's binding refuses: use `render::array_layers`.
- A copy from an `ImageBitmap` runs at submit: close the bitmaps after it (`RasterLayer::release`).
- A buffer written during a frame holds its last content for every draw of the frame: record the draws, write the
  buffers once, then encode.
- A pass with a depth attachment needs every pipeline to declare it (`render::no_depth`).
- WGSL wants derivatives (`fwidth`, `textureSample`) before any branch that depends on the pixel; `patch` is a
  reserved word.
- WGSL errors come as GPU errors: reported in the console (`on_uncaptured_error`, error scopes), never a panic.
- A range of instances is drawn from a slice of its buffer (`set_vertex_buffer`), not from a first instance.
- A pass cannot clear its stencil midway: a triangle over the screen draws 0 into it. Beginning the pass again
  instead would store and load every sample of a multisampled frame.
- Clip depth from 0 to 1: WebGL's depth bias `2 × near × fraction` is `near × fraction` here.
- WGSL wants `textureSample` and `fwidth` in uniform control flow: a fragment input (flat or not) is not uniform, so
  every sample and derivative comes first, then the branches (`symbols.wgsl`, `extrusions.wgsl`).
- `pass`, `patch`, `class` and `from` are reserved words in WGSL too.
- A switch of a pipeline (textured or not) as an `override` constant: branching on it is uniform, the samples and
  derivatives may follow it.
- WebGPU has no `generateMipmap` (`isard_rhi::wgpu::mips`, computed in the frame's encoder: `Memory::encode_mips`); a compressed texture's first level must be a whole number of
  blocks, its copies of whole blocks (`physical_size`).
- `queue.write_buffer` goes through the page's transfer buffer to the GPU process: megabytes of it hold the main
  thread (`CommandBufferProxyImpl::WaitForToken` in a trace). A buffer's first content goes in at its creation
  (`create_buffer_init`, mapped: memory of its own).
- A uniform struct's size is a whole multiple of 16 bytes (the page's uniforms padded, `inputs`).
- One WGSL file for two pipeline layouts (`extrusions.wgsl`: the extrusion layer's, the vector tiles' blocks): what
  only one binds comes in a function each layer prepends (`block_value`).

## Its place, and why

- **The renderer's layer, one crate.** The only crate that knows the GPU: replacing the renderer one day means
  rewriting this crate alone. One frame encodes every layer together on one device (shared shadows, picking, the
  order of the passes), so it is not cut into crates by trade; its `render/layers/*` already follow the trades, and
  will be grouped under their names once the draw lists cover them (#501).
- **What it uses.** The pure crates: `isard-geodesy`, `isard-map`, `isard-graphic-engine`, `isard-analysis` and
  `isard-layers` (natively with their decoders: Draco, KTX2, LAZ, Brotli). No pure crate depends on it (`scripts/lint/dependency-rule.ts`).
- **Cargo's layout.** `src/`: the code, its WGSL beside it, each module's unit tests inline at its end.
  Its frames drawn natively, headless, are compared with their pictures by the native application's tests
  (`apps/native/tests/wgpu.rs`).

The trades and the rules for the whole repository: [where the domain code lives](../../../../docs/contribute/domain.md).
