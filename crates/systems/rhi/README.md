# isard-rhi

> **The interface of the graphics API isard draws through, and its backends.** The GPU's memory (buffers, tables,
> images, targets, made through a port and held by handle) and the description of a pipeline (its vertices, its
> steps' depth, stencil and blending), without any layer's material. The backends, chosen when building as Cargo
> features: `wgpu` (WebGPU in the browser; Vulkan, Metal, DirectX 12 natively) and `metal` (Metal without wgpu).

```sh
cargo test -p isard-rhi --all-features   # the memory's handles and tables; on a Mac, Metal's memory read back and a
                                         # module translated to the Metal Shading Language
```

| Module | |
|---|---|
| `memory` | the GPU's memory port (`Gpu`), and a memory without a GPU for tests (`Numbers`): buffers, uniforms, tables (an entry per texel, `TABLE_WIDTH` wide, their WGSL `TABLE_WGSL`), arrays and atlases of images, compressed images, a platform's image copied into one (`Gpu::copy_image` of an `ImageSource`: RGBA pixels written on every backend, an `ImageBitmap` copied by WebGPU's `copyExternalImageToTexture` on the web, hence `web-sys`, optional behind `wgpu`), targets, reads back; each object held by an owned handle (`Buffer`, `Table`, `Image`, `Read`) given back when dropped and freed once no list can name it (`Released`, `Slots`); a group of objects bound together (`Group`) |
| `encode` | a render pass as the renderer records it on any backend: the pipelines a module's steps make (`Pipelines`: a module from its WGSL and overrides, a step's pipeline into its `Attachments`), the commands of a pass (`RenderPass`: a pipeline, a group bound, vertex buffers, draws, the stencil's reference and its clearing, a scissor cut to the target by one rule for every backend: a layer's columns, the picking pass's block) |
| `pipeline` | a pipeline's description: its vertex buffers and attributes (`Vertices`, `VertexBuffer`, `Attribute`, `Format`, `Rate`), how they make triangles (`Topology`, `Winding`), each step's entry points, depth test and write, stencil and blending (`Step`, `Compare`, `Stencil`, `Blend`) |
| `wgpu` (feature `wgpu`) | `device`: the adapter, the device and its queue, the frame's target (a canvas, a window, a texture of its own), its depth and samples; `memory`: the memory port on wgpu, the groups binding its objects kept by what they bind, the reads mapped back (`Mapped`); `pipeline`: a description as wgpu's states; `table`, `mips`: the tables' textures, mipmaps drawn on the GPU; `encode`: `encode`'s traits on wgpu (`WgpuPipelines`: a module's groups' layouts read from its WGSL by naga, its uniforms at a dynamic offset; `WgpuPass`: a group made once and kept by the memory, not bound again while it stays the same) |
| `metal` (feature `metal`) | `shaders`: the WGSL translated to the Metal Shading Language by naga, each resource given a slot of its kind; on Apple's systems, `device` (the system's device, a module compiled), `encode` (`encode`'s traits on Metal: `MetalPipelines`, `MetalPass`, the samplers and empty textures a group leaving a binding empty takes: `Defaults`), `memory` (the memory port on Metal) `frame` (a frame begun and sent, `Metal`: its textures of 4 samples a pixel, resolved into a window's drawable or a texture read back, its time on the GPU) and `pipeline` (a description as Metal's states) |

What it does not know: the layers, their materials (`isard-graphic-engine::renderer::material` says which material is
drawn with which vertices and steps in which pass), the frame's graph and its passes, the WGSL itself
(`isard-graphic-engine::shaders`). Who uses it: the renderer's draw lists (`isard-graphic-engine::renderer`), and
today the former base's layers and renderers (`legacy/crates/scene`, `renderers/wgpu`), which walks
a frame's graph on wgpu itself until the renderer's frame function (`isard-graphic-engine::renderer::frame::nodes`,
which drives Metal's already) drives it too.

Pitfalls met on Metal:

- a module reading a runtime-sized array's length (the splats' compute) takes a buffer of the storage buffers' sizes:
  naga wants its slot (`sizes_buffer`), else the entry point is not written;
- `unpack2x16float` needs naga's `SHADER_FLOAT16_IN_FLOAT32`, which Metal has natively (and wgpu gives every device);
- without CoreGraphics linked, `MTLCreateSystemDefaultDevice` finds no device in a process with no window.

The dependency rule (`scripts/lint/dependency-rule.ts`) holds it to this: without a feature, no GPU API in its tree;
with `metal` alone, no wgpu (the second backend proves the renderer does not need wgpu, #529). Vulkan goes through
wgpu: a backend written with ash comes only if a measurement of the draw list shows wgpu's CPU cost past the frame's
budget ([the target architecture](../../../docs/contribute/target.md)).
