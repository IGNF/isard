# The host contract (draft)

What a renderer, or a host's own 3D engine, implements to draw isard's scene: the contract `isard-bindings-engine` and
the renderer on Metal already follow, written down, and what it lacks before another engine (a three.js application, say)
can take it. A draft: its open questions are at the end ([#538](https://github.com/IGNF/isard/issues/538)).

## Why

isard prepares a scene without a GPU: its layers' tiles loaded and selected, their meshes built, their styles and
labels placed, the frame's passes ordered (`isard-layers`, `isard-map`). Drawing it is the backend's:
today wgpu (WebGPU, Vulkan, DirectX 12, Metal through wgpu) and Metal without wgpu. Both draw the
same lists from the same WGSL, their pictures compared pixel for pixel (0.00 to 0.02 % apart on the native tests).

Two levels for a host, both kept possible:

1. **Data**: the computations of `crates/domain` alone (tiles' meshes, buildings' blocks, labels placed, the relief, the
   projections), drawn by the host with its own materials. The loosest coupling; the host rewrites the look.
2. **Draw lists**: the host implements this contract, as the renderer on Metal does: isard's pictures, the host a thin layer.

**Not the custom layers.** [`addCustomLayer` and `isard/three`](../layers/custom) are the other way round: a three.js
scene (or raw WebGPU or WebGL) drawn inside isard's frame, at its place among the layers. This page is about isard's
scene drawn by someone else's engine.

**What can be tried today.** Nothing of this contract is exported to JavaScript yet, and neither level has a JS API:
it is Rust (`isard-map`, `isard-layers`). To see the lists a host would get, without a GPU:
`cargo run --release -p isard-tools -- draws` (the scene's draw lists and the frame's walk) and `-- tiles` (the tiles
a camera chooses); to see a second host drawing them, the native app on Metal
(`cargo run --release -p isard-native -- --backend metal`).

## Words

| isard | WebGPU | three.js |
|---|---|---|
| a material (`Material`) | the pipelines of a shader module | a `ShaderMaterial` (or `RawShaderMaterial`) |
| a step (`Step`) | a render pipeline's state: entry points, depth, stencil, blend | the material's `depthTest`, `depthWrite`, `blending`… |
| a group (`Bindings`, `Group`) | a bind group | the material's uniforms and textures |
| a table | a texture read with `textureLoad` (no filtering) | a `DataTexture`, `NearestFilter` |
| an array, an atlas | a 2D array texture | a `DataArrayTexture` |
| a target off the frame (`Offscreen`, `Gpu::target`) | a texture rendered into | a `WebGLRenderTarget` |
| a draw list (`DrawList`) | the draws of one or more render passes | a layer's meshes, in order |
| a dispatch list (`DispatchList`) | compute passes | none: three's WebGL renderer has no compute |
| the blocks (`Material::Blocks`) | | the extruded buildings |
| a probe (`probe`) | a small depth read back | a `readRenderTargetPixels` a frame later |
| the map's update (`MapView::update`) | | the map's layers, each prepared in its order |

## What a backend implements today

### The memory port (`isard_rhi::memory::Gpu`)

A layer holds no GPU object: it asks the backend for one and keeps an **owned handle** (`Buffer`, `Table`, `Image`,
`Read`), given back to the backend when dropped (freed at the next `release`, after the frames using it).

| Method | What |
|---|---|
| `buffer`, `uniforms`, `write` | vertex, index and instance buffers; uniforms; written from the layer's own bytes (borrowed: nothing copied) |
| `table`, `grid`, `write_table`, `write_rows` | tables read with `textureLoad` (a feature's style, a page table) |
| `array`, `atlas`, `write_region`, `write_array` | arrays of images (a raster's pool of tiles, the glyphs' and icons' atlases, an application's textures) |
| `image`, `compressed`, `block_formats` | a mipmapped image (a model's texture), a compressed one (BC, ETC, ASTC) and the formats the GPU reads |
| `target`, `target_layers` | targets off the frame (the sun's map, the scene's depth packed in a color, a layer's colors) |
| `read`, `take` | a region of an image read back: asked, copied by the next commands, taken once the GPU is done (never waiting) |
| `release` | the handles dropped since given back |

### The materials (`isard_graphic_engine::renderer::draw::Material`, `material.rs`)

A **material is described, not compiled**: its WGSL module (`Material::shader`, assembled by `draw::shaders` for every
backend), its vertex buffers and their attributes (`Vertices`), its primitives (`Topology`, `Winding`, culling), and
for each pass it takes part in its **steps** (`Step`: vertex and fragment entry points, depth write and test, stencil,
colors written, `Blend`), and its targets off the frame (`Offscreen`). A backend makes its pipelines from that
description; nothing about a material is backend code.

Some 40 materials today: the ground (`Ground`, `Caps`, its pages' `ComposePage`, `RasterReprojection`) and the backdrop
(`Space`, `Atmosphere`, `Globe`), the vector tiles' (`Blocks`, `TileFills`, `TileLines`, `TilePickedLines`, `TileGlow`,
`TileCircles`), the data layers' (`Circles`, `Lines`, `Fills`, `Volumes`), the city's (`Tiles3d`, `TilePoints`,
`Models`, `Splats`, `SplatsAlone`, `SplatsCompose`), the point clouds' (`Points`, `Edl`), the network's (`Network`,
`NetworkHeat`, `HeatBlur`, `HeatLay`), the flows' (`Flow`), the labels' (`Symbols`), the images' in the scene
(`Panorama`, `Projector`, `Quad`), the analyses' (`ViewshedCompare`, `ViewshedTint`, `ViewshedVolume`, `Outline`), the
immersive sessions' (`Eye`, `EyeRays`), the frame's (`Shade`, `DepthCopy`, `RasterMask`), and an application's own
(`Custom`: its WGSL, uniforms by name, textures, attributes; interned at run time).

A draw binds **groups** (`Bindings`, per material): group 0 the view (`isard_graphic_engine::renderer::view::ViewUniforms`, the same for every
material that reads it), groups 1 to 3 the material's, each a slot of uniforms and up to nine objects of the memory
(`Group`: the object of binding `i + 1` at `i`, samplers the backend's). A layer answers for its draws through
`Resources`: `mesh` (its buffers), `bindings` (its groups), `offscreen` (its targets off the frame).

### The lists (`DrawList`, `DispatchList`)

A layer prepares, each frame, a **draw list**: its draws in order, each a material, a mesh and a group handle, spans of
indices or instances; the passes it takes part in (`Pass`: `Color`, `Depth`, `Lights`, `Pick`, `Offscreen`). Its
computations come as a **dispatch list** (`draw::compute`: a kernel, its groups, its workgroups: a 3D tile's splats
sorted and projected), run before the frame. A host without compute (three.js's `WebGLRenderer`) cannot run it: the 3D
Tiles' splats are the one list that needs compute today.

### The frame's graph (`isard_graphic_engine::renderer::graph`)

The frame's passes in their order (`FRAME`), each with what it reads and writes (`Resource`) and which of the layers'
passes it draws: the relief's ground depth, the sun's map, the scene's depth, the layers' off-frame targets, the
viewsheds' and projectors' depths, the page's layers, the depth copied, the frame, the shadows, the lights, the labels
above the shadows, the overlays, the features' ids, the effects, the picking pass. The graphic engine's walk turns the
scene into the nodes to draw (`Drawn`: a view, a target or the frame, its parts: lists in a pass); a part the scene
does not describe yet stays the backend's at its place (`Resources::backend`).

### A frame, from the host's side

1. The host's ports answer (`isard_system::platform`: the clock, the tasks; `isard_layers::xyz::host`: the network, the decoded images).
2. The map takes its results in, selects its tiles and uploads them (`MapView::receive_tiles`,
   `stream_layers`, `upload_layers`), the labels are placed, then each layer's draws are listed (`MapView::update`).
3. The backend runs the dispatches, walks the graph (`isard_graphic_engine::renderer::frame::walk`) and encodes each node.
4. After the frame: the tiles past the memory budget unloaded (`keep_to_budgets`), the probes and the depth copy read back (`Gpu::read`), the handles released.

`apps/native` is this loop end to end, on wgpu and on Metal alike: the reference for a new host. Read it from
`apps/native/src/app/event_loop.rs` (the window and its loop), then `apps/native/src/app/native_map.rs`,
`NativeMap::draw_frame` and its `impl ViewHost`: what the application alone knows of a frame (its clock and wake-ups, what it feeds the
map with, its images in the scene, the window it draws into, its picking passes). The frame itself is written once
for every host, in `isard_layers::layered_map::frame`: `ViewFrame::run` is the frame
(its steps one after the other, the last of them `draw_view`: the targets, the layers' draws listed, the shadows and
the analyses, the scene assembled, walked and handed to the host's `draw`), asking the host through the port
`ViewHost` (`isard_layers::layered_map::view_host`). What each step does to the map and its layers is in the same file:
the results taken, the uploads, the labels, the layers prepared in their order (`LayerPreparation::prepare_layers`), the
scene's assembly (`scene`, `listings`, `write_lists`). What a host holds of a map it shows is
`isard_layers::layered_map::view::MapView`, with what a frame prepares beside the layers (the targets, the shadows, the
viewshed and the sight lines); the pick and the probes are in
`isard_layers::layered_map::probes_and_picking`. A host drawing layers
outside the draw lists prepares them through `view_host::OwnLayers` (`ViewHost::Own`) and draws them in `ViewHost::draw`.

## Conventions, implicit today

To write down as the contract's, so that a host that differs knows where:

- **Depth**: clip depth 0 to 1, near 0 (WebGPU's), tested `LessEqual`, cleared to 1; a scene's depth packed in an
  RGBA8 color (24 bits, alpha 0 where nothing was drawn) where a later pass reads it.
- **Frames**: the view's local frame around the camera, matrices made in f64 relative to it (`View`); a layer's
  anchor east, north, up (`View::enu_matrix`); geometry in f32 near its anchor.
- **Faces**: counterclockwise on screen the front (`Winding::Counterclockwise`; the ground's grid clockwise).
- **Colors**: written as they are, no sRGB conversion by the target (straight alpha in, the blends `Blend` names);
  the canvas not sRGB.
- **Multisampling**: the frame 4 samples a pixel, resolved; the targets off the frame single-sampled.
- **Shaders**: WGSL the source; naga writes MSL (Metal), and would write HLSL, SPIR-V or GLSL.

Against three.js's defaults: its `WebGLRenderer` clips depth from −1 to 1 (isard's custom layers already convert:
`frame.matrixAt`), its color management converts to sRGB on output (`ColorManagement`, `outputColorSpace`) where
isard writes colors as they are, and its matrices are f32 in world space where isard's are made in f64 around the
camera; front faces are counterclockwise in both.

## What a host outside isard still needs

- **A negotiable graph**: which nodes isard needs and which the host provides (its camera, its shadows, its picking,
  its frame target), and how the host's own drawing interleaves with isard's (the host's layers before, after, between).
- **Materials a host may skip**: a host implementing some materials (the blocks, the features) and telling the scene,
  the layers needing the others left out or falling back.
- **A material by its interface, not its shader**: its inputs, uniforms and tables (byte layouts), bindings, what it
  writes in each pass; isard's WGSL the reference implementation, a host's own shaders allowed (three.js's GLSL)
  where the pictures compare and the layouts test alike.
- **Versioning**: the contract named and versioned as a public API (its types, the layouts), not an internal
  interface; a change of it a version's.
- **A JavaScript host's boundary**: no WebAssembly call per object; a frame's writes batched in shared typed arrays,
  once a frame (measured against isard's own renderer: CPU per frame, long tasks).

## Open questions

1. **Which level** for a host first: data (its own materials, isard's meshes), or draw lists (isard's look in a
   three.js scene)?
2. **The frame**: who owns the camera, the depth buffer, the shadows, picking? Does the host draw into isard's frame,
   or isard into three.js's render target?
3. **The materials**: which first (the buildings' blocks, the vector tiles' fills and lines, the labels)? GLSL written
   by hand for three.js, or naga's translation of isard's WGSL?
4. **The memory**: three.js's `BufferAttribute`s and `DataTexture`s behind isard's handles, written from shared typed
   arrays? Who frees them?
5. **The conventions** above: which differ in three.js (its depth, its color management, its frames), and which side
   converts?
6. **The schedule**: a first three.js host drawing one material (the blocks) against isard's pictures, as Metal's
   first step was (#529).
