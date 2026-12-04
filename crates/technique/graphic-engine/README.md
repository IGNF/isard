# isard-graphic-engine

> **How isard draws and computes, without knowing what a map is.** No longitude, no date, no data format with a
> map's meaning, no MapLibre style: the domain crates set its parameters, it never imports them.

```sh
cargo test -p isard-graphic-engine   # tests/shaders.rs: every WGSL module validated as WebGPU takes it, translated to
                                     # Metal's language and, on a Mac, compiled
```

| Module | |
|---|---|
| `formats::protobuf` | the protobuf wire format read field by field, bounds-checked (the vector tiles of `isard-layers` and the glyph ranges read their messages with it) |
| `scene` | the geometry made ready for the GPU, without a GPU: polygons triangulated and cut along a grid with their prisms (`shapes`), a polygon under a point found on the CPU (`shapes::pick`: the fills, not drawn into the picking pass), lines cut into pieces sorted by square (`pieces`, `polylines`), rings and lines cut to a box (`clip`), lines simplified (`simplify`) |
| `renderer` | what the renderer draws, described for any backend of `isard-rhi`: the layers' draw lists (`draw`: each draw's material, mesh, bindings by handle and spans, the passes it takes part in), each material by its interface (`material`: its vertices and its steps in each pass), materials an application describes at run time (`custom`), the compute kernels' dispatches (`compute`), the frame's passes as a graph, what each reads and writes (`graph`), the frame walked from it into its targets without a GPU (`frame`: `Scene`, `Targets`, `walk`), a node's lists encoded into a render pass of any backend of `isard-rhi` (`encode`: the materials' pipelines made from their descriptions, the stencil prepared per step, each draw's view, groups, buffers and spans), the view's uniforms (`view`), the picking pass (`picking`: drawn into a block around the cursor on any backend, its pixels read back a frame or two later, the nearest feature in the radius, at most 8 requests in flight, each keeping its layers' numbering per node from the frame that drew it); and a vector tile's features' styles (`isard-data::style`) packed into the texels its shaders read |
| `shaders` | every WGSL module the backends make (`Shader`), one source for wgpu and Metal, the `.wgsl` files beside it; an application's uniforms laid out as WGSL lays them (`inputs`) |
| `spatial` | the `SpatialTree`: the one tree of every hierarchical source, in columns with `u32` indices (bounding spheres, geometric errors, parents, blocks of children) ready for the GPU, its free slots reused |
| `streaming` | the traversal of a `SpatialTree` by error on screen, generic over its `Source` (the children it computes) and its `View` (a node's error on screen): the nodes wanted (hysteresis, at most 400), those drawn while others load (a loaded ancestor, the finer ones drawn before), the requests made once wanted long enough, cancelled once unwanted, asked again after a failure, the contents kept out of view within a budget in bytes, the branches left long ago pruned |

The backends walk the graph on their API today (`legacy/crates/renderers/wgpu`'s `render::draw`,
`legacy/crates/renderers/metal`'s `draw`): the frame function that drives both comes to `renderer` with the vector
tiles' renderer (slice 5 of the migration).

Its other modules (the rest of `scene` and of `renderer`, `time`, and the other generic formats:
glTF, meshopt, Draco, KTX2, Basis, SQLite) come here as they are ported: see
[the target architecture](../../../docs/contribute/target.md).
