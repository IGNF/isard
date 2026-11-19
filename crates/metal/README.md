# isard-metal

> **The engine's second renderer: Metal, without wgpu ([#529](https://github.com/IGNF/isard/issues/529)).** It draws
> the draw lists the layers make (`isard_core::draw`), through the GPU's memory port (`draw::gpu`), from the same WGSL
> as `isard-wgpu` (`draw::shaders`), translated to the Metal Shading Language by naga. Its proof: the native scenes
> drawn by both renderers and compared image by image; its purpose: replacing the renderer in ten years means writing
> one crate like this one, and nothing of wgpu leaks into the scene meanwhile.

```sh
cargo test -p isard-metal     # every module translated to MSL; compiled by the system's Metal device on a Mac
```

## What is where

| Module | |
|---|---|
| `shaders` | each WGSL module parsed and validated by naga (the version wgpu uses), its overrides given their defaults, translated to MSL; each resource `@group(g) @binding(b)` given a slot of its kind's argument table (buffers, textures, samplers, in the order of the groups and bindings), the storage buffers' sizes the next buffer, the vertex buffers from the top of the buffer table down |
| `device` | the system's Metal device (objc2-metal), its queue, a module's MSL compiled into a library (Apple's systems only) |
| `memory` | the GPU's memory port (`draw::gpu::Gpu`) on Metal: buffers made with their bytes shared with the CPU, uniforms and tables in the GPU's memory written by copies from staging buffers, the copies of a frame committed before it (`flush`) so that a frame in flight never sees the next one's writes; what was given back freed at the frame's start |

## Where it goes

The steps of #529: the view's uniforms (`draw::view`), the overlay's resources on the memory port, then the materials
one by one (the blocks first, in the frame's colors, the sun's
depth, the lights and picking), each compared with wgpu's pictures of the same scene.

## Pitfalls met

- A module reading a runtime-sized array's length (the splats' compute) takes a buffer of the storage buffers' sizes:
  naga wants its slot (`sizes_buffer`), else the entry point is not written.
- `unpack2x16float` needs naga's `SHADER_FLOAT16_IN_FLOAT32`, which Metal has natively (and wgpu gives every device).
- Without CoreGraphics linked, `MTLCreateSystemDefaultDevice` finds no device in a process with no window.
