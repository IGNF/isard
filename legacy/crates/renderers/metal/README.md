# isard-metal

> **The engine's second renderer: Metal, without wgpu ([#529](https://github.com/IGNF/isard/issues/529)).** It walks
> a frame's graph on Metal: the draw lists the layers make (`isard_graphic_engine::renderer::draw`), each material's
> pipelines made from its description, on the Metal backend of [`isard-rhi`](../../../../crates/systems/rhi/) (the
> device, the GPU's memory port, the WGSL of `isard_graphic_engine::shaders` translated to the Metal Shading Language
> by naga, a pipeline from its description). Its proof: the native scenes drawn by both renderers and compared image
> by image; its purpose: replacing the renderer in ten years means writing one backend like this one, and nothing of
> wgpu leaks into the scene meanwhile.

```sh
cargo test -p isard-metal     # the blocks, a vector style's tiles and the ground drawn (tests/pictures.rs) and
                              # compared with wgpu's pictures of the same scenes
```

## What is where

| Module | |
|---|---|
| `draw` | the draw lists on Metal (`Renderer`), a frame's passes in turn as the scene walks them (`isard_graphic_engine::renderer::graph::Drawn`: its view, its parts in one render pass, its target or the frame; `draw_nodes`: the shadows over the frame, the lights added on its depth, then the page's effects): each material's pipelines made from its description (`isard_rhi::metal::pipeline`), each draw's mesh and groups (`renderer::draw::Bindings`) bound at its module's slots (`isard_rhi::metal::shaders`), an empty texture of the binding's kind where the scene leaves one empty; the frame's colors drawn 4 samples a pixel into a texture read back |
| `raster` | the Metal memory as the raster sources write it (`HostImages`): a host's decoded image written into a pool's slot |

What leaves this crate next: the walk of the frame's graph goes to the frame function of
`isard-graphic-engine::renderer` (slice 5 of the migration, `docs/contribute/target.md`), which drives both backends
of `isard-rhi`; the crate then goes.

## Where it goes

`tests/pictures.rs` makes each of `isard-wgpu`'s native scenes (`legacy/crates/renderers/wgpu/tests/native.rs`: the blocks, a vector style's
tiles, the ground and the relief, the backdrop, the sun's shadows and the night, the effects, the circle, line, fill and
volume layers, the network, the flows, the labels, the models, the 3D Tiles and their splats: `tiles3d_splats`, the
point clouds with and without Eye-Dome Lighting: `copc`, `copc_edl`; each cut by a clipping volume too:
`tiles3d_clipped`, `tiles3d_splats_clipped`, `copc_clipped`, `copc_edl_clipped`) with the scene's layers
(`isard-scene`) in Metal's memory, draws them from the same draw lists, the same WGSL and the same material
descriptions, and compares them with wgpu's pictures: every one 0 pixels apart; its picking answers as wgpu's at a grid
of points. The splats sorted and projected by Metal's compute (`Renderer::dispatch`: the scene's dispatches,
`isard_graphic_engine::renderer::compute`, each kernel's pipeline translated from the same WGSL); a layer's targets off the frame
drawn as the graph's "offscreen" nodes (passes of several colors); the clipping volume in every view's uniforms, the
materials and kernels reading it made in a cut variant. Next (#529): the custom layers, then the whole native app.

What it compares with lives in `legacy/crates/renderers/wgpu/data/native/`, not here: wgpu's pictures (`<name>.png`), its
picking's answers (`picking*.txt`) and the model both draw (`model.glb`, written by wgpu's test). They are wgpu's
output, the reference Metal is held to: `ISARD_NATIVE_UPDATE=1 cargo test -p isard-wgpu --test native` writes them, and
removing one there breaks this crate's test of the same name.

## Pitfalls met

- A module reading a runtime-sized array's length (the splats' compute) takes a buffer of the storage buffers' sizes:
  naga wants its slot (`sizes_buffer`), else the entry point is not written.
- `unpack2x16float` needs naga's `SHADER_FLOAT16_IN_FLOAT32`, which Metal has natively (and wgpu gives every device).
- Without CoreGraphics linked, `MTLCreateSystemDefaultDevice` finds no device in a process with no window.
