# isard-bindings-engine

isard's engine on WebGPU, compiled to WebAssembly (`isard_webgpu_bg.wasm`). Built natively too, through Vulkan, Metal
or DirectX 12 (`libisard_bindings_engine`; `Engine::headless`: a frame drawn into a texture and read back, `apps/native/tests/wgpu.rs`; `Engine::windowed`: a window's
surface, the native application [`apps/native`](../../apps/native/)): what it asks of its host is behind ports
(`isard_layers::xyz::host`, the browser's in `cartography/page.rs`, the native one `isard_layers::xyz::native`, its `Images` (`isard_system::native::images`) answering later from the
host's threads), and a native host moves the camera through the same methods as the page (`pan`, `zoom_at`, `rotate`,
`camera_as_moved`, `ground_mercator`). What needs no GPU is in `crates/domain/layers`
(and the workers' modules), tested natively.

## A frame at a glance

```mermaid
flowchart TB
  camera["camera moved, tile arrived → redraw"] --> results
  results["MapView::take_results, stream, upload_next<br/>the tasks' results, the tiles wanted, their uploads"] --> update
  update["MapView::update<br/>labels placed, each layer updated: its buffers, its draw lists"] --> walk
  walk["frame::walk<br/>the scene's lists into nodes, in the graph's order"] --> offscreen
  subgraph gpu["Renderer::draw: one node after the other"]
    offscreen["off the frame<br/>pages masked · heat map · EDL · splats' projection (compute)"] --> depths
    depths["scene depths<br/>from the sun, from the camera"] --> frame
    frame["the frame's pass (4× MSAA)<br/>backdrop → ground → layers → shadows → lights → labels"]
    frame --> effects["the features' ids, the page's effects"]
  end
  effects --> submit["submit, present"]
  pick["requestPick"] -.-> pickpass["picking pass → buffer → pollPick"]
```

## Where things are

- One crate (`isard-bindings-engine`, `wgpu =30.0.2`) built in WebAssembly (`isard_webgpu`) and natively. Natively, the 3D Tiles
  and the models are loaded through the application's network and image decoder, decoded as in the browser (Draco,
  KTX2, the features' colors and properties, the decoded tiles' cache); the point clouds (COPC, EPT, Potree) read by
  range requests through the application's network, their nodes decoded by decoding threads as the workers decode
  them; without the custom layers and the immersive sessions yet.
  - `host.rs`: which host the engine is built for, and what its exports take and return of it (the application's
    loaders and images, an error): the page (`cartography::page::Browser`) or isard's own natively
    (`isard_layers::xyz::native::Native`); `js.rs` the JavaScript values the web adapter returns. The
    exports taking or returning JavaScript values are in `#[cfg(target_arch = "wasm32")]` blocks, the others plain
    methods natively.
  - `engine.rs` and `engine/`: the engine itself and what every trade's exports share: the frame loop (`frame`), the
    sun's shadows (`scene`), the GPU timings (`timing`), what is under the pointer (`picking`: `pick`, `surface`), the
    page's task host (`tasks`), and what is drawn through wgpu itself binds: `shared` (`Shared`, `engine.shared`: the
    groups' layouts of the passes written by hand, the empty textures, the draw lists' pipelines), `view` (the view's
    uniforms, `isard_graphic_engine::renderer::view`, as group 0), `grid` (the tiles' mesh).
  - `camera.rs` and `settings.rs`: the camera's exports (set, moved, cast on the ground) and the settings'.
  - One module a trade, the page's API of its layers (`addFills`, `setPointCloudStyle`…: its exports to JavaScript, the
    page's values read) over the layers of `isard-layers`, which hold their state and write their draw lists:
    `cartography` (`raster` and the page as its host, `page`; `vectors`, `symbols`), `data` (`features`: lines,
    circles, fills; `follow`: a WFS followed), `relief` (the relief, its altitudes), `geodesy` (the geoid), `city`
    (`extrusions`, `tiles3d`, `models`, `placed`, `volumes`), `lidar`, `imagery`, `weather` (`flow`, `street_wind`, `grids`), `networks`, `analysis` (the clipping volume, the
    viewshed, the lines of sight). `scripts/lint/trades.ts` checks these names. `xr` is an immersive session's eyes.
  - `custom/`: what the page draws itself: `page_layers` (its own WebGPU drawing), `shader` (its geometry and WGSL
    through the engine's pipelines), `ground` (its WGSL over the ground's tiles, bound by
    `cartography/raster/pass.rs`), `inputs` (the uniforms and textures of its WGSL, laid out by
    `isard_graphic_engine::shaders::inputs`).
  - `layer.rs`: the map holds the layers of `isard-layers` themselves (`isard_map::map::layer::Layer`: `update`, then
    `lists`, `dispatches`), drawn by the renderer; `OwnLayer` is what the engine still draws through wgpu
    itself (the page's own WebGPU layers, a ground layer's WGSL), found by its type (`own`, `own_mut`) and drawn at
    its place in the frame's pass (`engine/frame.rs OwnDraws`). The frame is one pass, multisampled (4 samples,
    `antialias`), its samples and depth not kept past it; the stencil is kept between its layers as the renderer
    prepares it (`isard_graphic_engine::renderer::encode::StencilUse`).
  - `engine/frame.rs`: the page's part of the frame (`impl ViewHost for Engine`). The frame is
    `isard_layers::layered_map::frame::ViewFrame`'s, the same as on Metal: the scene of the frame (the backdrop, the
    ground, the layers' draw lists), walked from the graph's order
    (`isard_graphic_engine::renderer::frame::walk`) into nodes. The engine adds what is the page's (the canvas or an
    eye's texture, its effects, its own layers) and has the nodes drawn by the renderer every backend shares
    (`isard_graphic_engine::renderer::frame::nodes::Renderer`) on `isard_rhi::wgpu`: each material's pipelines are made
    the first time it is drawn in a pass (`isard_rhi::wgpu::encode::WgpuPipelines`), each group from its description
    (`isard_rhi::memory::Group`) and the layouts read from the WGSL. A layer holds no wgpu group or pipeline.
  - The GPU's memory port on wgpu is `isard-rhi`'s (`isard_rhi::wgpu::memory::Memory`, in `Shared`): the buffers and
    tables the layers hold by handle, looked up while a pass is encoded, the groups binding them made and kept by
    `GroupKey`. What the layers gave back is freed by every way a frame is drawn (`Gpu::release`): after
    the page's draw (the purge of the renderer's frame, `isard_graphic_engine::renderer::frame`), before an immersive
    session's eyes; a way of drawing that skips it would keep every object given back. The device and the frame's target are `isard_rhi::wgpu::device::Device`.
- The sun's shadows and the night (the renderer's, `isard_graphic_engine::renderer::shadows`, drawn by `engine/scene.rs` with its targets;
  `scene.wgsl`): the solid scene's depth from the sun (a depth
  map read by comparison) and from the camera (its depth packed in a color, `view.wgsl`'s `fragment_depth`) before the
  frame's pass (the graph's nodes `SunDepth` and `SceneDepth`; the 3D Tiles' sun matrix in their uniforms); the
  darkening multiplied into the frame, then the lights (the materials' `Lights` steps: the buildings' and 3D Tiles' lit
  windows, the landmarks floodlit, the lit streets' glow, the models' glow; added on the very faces drawn, `@invariant`
  positions), then the labels (`Layer::above_shadows`, in their night colors).
- Picking (`engine/picking/pick.rs`): `requestPick` draws the picking pass at once (`MapView::draw_pick`, the layer's ordinal
  in the view's group, `pick_color`; a batch's or tile's first handle in its anchor, `pick_base`) and copies its
  pixels into a buffer; `pollPick(id)` answers once it is mapped. `map.pick` and `pickFeature` are Promises. Fills on
  the CPU (`Layer::pick_ground`). Pure parts in `isard_graphic_engine::renderer::picking`.
- The decoding workers run the 3D Tiles module (`isard_tiles3d_bg.wasm`, `bindings/tiles3d` over `isard-layers`' `city::tiles3d::task`), not the
  engine: the engine takes what they decode. The tiles' loading state (`isard_graphic_engine::streaming::budgets`) and vertices
  (`isard_graphic_engine::renderer::meshes::vertices::points`) are shared there too.
- In `crates/domain/layers`, shared with the workers' modules and tested natively, the base: the line layers' pieces
  (`isard_graphic_engine::scene::polylines`); the layers' anchor is `isard_graphic_engine::renderer::overlay`, the fills' prisms
  (`isard_graphic_engine::scene::prisms`; their picking in `isard_graphic_engine::scene::shapes`), the raster tiles' pool and a 3D tile's drape rows are
  `isard_graphic_engine::renderer::pages`, the relief's altitudes `isard_layers::relief`; and each trade's folder: the labels, their placement and fading (`isard_layers::labels::placement::Labels`:
  the engine uploads what it holds), the vector tiles' sublayers' translation and patterns' origin
  (`isard_graphic_engine::scene::sublayers`), the extruded blocks (`city::extrusion`), the
  network's style, costs, default ramp and levels of detail (`networks`). The flows' field, particles and trails are
  `isard_graphic_engine`'s (`scene::flow`, `renderer::flow`), their layer `isard_layers::fields::layer`.
- What is under a point (`engine/picking/surface.rs`): the camera's depth of the solid scene copied every frame and read back
  a frame or two later (`surface`, the camera's pivot and grab), a probe looking down for `surfaceAt` and the floor a
  camera without relief settles on. The viewshed (`analysis.rs`, its state and passes `isard_analysis::visibility::viewshed::drawn`), the panoramas, projectors and quads the page sets (`imagery.rs`,
  drawn by `isard_graphic_engine::renderer::projections`), the
  custom layers (`custom/page_layers.rs`: the page draws with the engine's `GPUDevice` into the layer's targets), the GPU
  timings of the frames' parts (`engine/timing.rs`, read by `map.report()` and `bun run profile`).
- TypeScript: `engine-loader.ts` (the module loaded once), `map/engines.ts` (the engine made asynchronously).

## Pitfalls met

- A texture of one layer is viewed as a 2D texture, which an array's binding refuses: use `isard_rhi::wgpu::memory::array_layers`.
- A copy from an `ImageBitmap` runs at submit: close the bitmaps after it (`RasterLayer::frame_drawn`).
- A buffer written during a frame holds its last content for every draw of the frame: record the draws, write the
  buffers once, then encode.
- A pass with a depth attachment needs every pipeline to declare it (`engine::shared::no_depth`).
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

- **The page's engine, one crate.** The GPU is known by `isard-rhi`, behind its ports, and by what this crate still
  draws through wgpu itself (`custom/`, `cartography/raster/pass.rs`): replacing the renderer one day touches these alone. One frame encodes every layer together on one device (shared shadows, picking, the
  order of the passes), so it is not cut into crates by trade; its exports are grouped a module a trade.
- **What it uses.** The pure crates: `isard-geodesy`, `isard-map`, `isard-graphic-engine`, `isard-analysis` and
  `isard-layers` (natively with their decoders: Draco, KTX2, LAZ, Brotli). No pure crate depends on it (`scripts/lint/dependency-rule.ts`).
- **Cargo's layout.** `src/`: the code, its WGSL beside it, each module's unit tests inline at its end.
  Its frames drawn natively, headless, are compared with their pictures by the native application's tests
  (`apps/native/tests/wgpu.rs`).

The trades and the rules for the whole repository: [where the domain code lives](../../docs/contribute/domain.md).
