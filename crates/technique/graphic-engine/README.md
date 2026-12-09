# isard-graphic-engine

> **How isard draws and computes, without knowing what a map is.** No longitude, no date, no data format with a
> map's meaning, no MapLibre style: the domain crates set its parameters, it never imports them.

```sh
cargo test -p isard-graphic-engine --all-features   # tests/shaders.rs: every WGSL module validated as WebGPU takes
                                                    # it, translated to Metal's language and, on a Mac, compiled;
                                                    # tests/gltf.rs: the glTF decoder against glTF Transform
                                                    # (data/gltf.json, bun scripts/test/gltf-fixture.ts);
                                                    # tests/collada.rs: the COLLADA reader against the page's
                                                    # former reader (data/collada.json and data/collada/,
                                                    # recorded by the script of commit 26a5f05c)
                                                    # `renderer::meshes` and `images` are characterized by
                                                    # legacy/crates/tiles3d/tests/uploads.rs against
                                                    # tests/fixtures/mesh-uploads.json (moves with slice 20)
cargo bench -p isard-graphic-engine --all-features  # benches/formats.rs: glTF (meshopt, Draco, KTX2), meshopt streams
```

| Module | |
|---|---|
| `formats::gltf` | glTF 2.0 binaries read into meshes from a root matrix the caller gives: triangles, points, `KHR_gaussian_splatting` splats (`splats`, SPZ streams the caller inflates), the animations' rig as read (`animation`: clips, skins, morph targets, its bytes for the workers), `CESIUM_RTC` read for the caller; bounded against malicious files (`MAX_VALUES`) |
| `formats::meshopt`, `formats::draco`, `formats::ktx2`, `formats::texture` | `EXT_meshopt_compression` decompressed; Draco requests and geometry, decoded in Rust with the feature `draco` (draco-core); KTX2 images transcoded with the feature `ktx2` (basisu) into a `Format` the renderer maps; opaque images compressed to BC1 or ETC1 with their mips |
| `formats::collada`, `formats::xml` | COLLADA documents (`.dae`) read into the same meshes as glTF's (`image_paths`: the textures to fetch first; `decode`: the meshes of its scene in metres, its up axis and transforms applied, its materials' colors, transparencies and textures, their media types read from their bytes), through an XML tree; `xml` the text of an event, shared with `isard-services`' WMTS reader |
| `formats::bytes` | bytes read within bounds (`Error::CutShort`), a JSON chunk's padding, and `ReadBytes`: a range of a file read where it lies (an HTTP range request, a file on disk, memory) |
| `formats::sqlite` | `SQLite` files read in place, a page at a time through `ReadBytes`: the schema, a table's rows, a row by id, an index's first entry (the tiles of an `MBTiles` file, a `GeoPackage`); nothing written |
| `formats::protobuf` | the protobuf wire format read field by field, bounds-checked (the vector tiles of `isard-layers` and the glyph ranges read their messages with it) |
| `scene` | a model's rig posed at a clip's time (`rig`: the palette, the morph weights, `blend`); the geometry made ready for the GPU, without a GPU: polygons triangulated and cut along a grid with their prisms (`shapes`), a polygon under a point found on the CPU (`shapes::pick`: the fills, not drawn into the picking pass), lines cut into pieces sorted by square (`pieces`, `polylines`), rings and lines cut to a box (`clip`), lines simplified (`simplify`) |
| `renderer` | what the renderer draws, described for any backend of `isard-rhi`: the layers' draw lists (`draw`: each draw's material, mesh, bindings by handle and spans, the passes it takes part in), each material by its interface (`material`: its vertices and its steps in each pass), materials an application describes at run time (`custom`), the compute kernels' dispatches (`compute`), the frame's passes as a graph, what each reads and writes (`graph`), the frame walked from it into its targets without a GPU (`frame`: the frame function and its steps, `FrameSource`, the upload step `upload`, `Scene`, `Targets`, `walk`), a node's lists encoded into a render pass of any backend of `isard-rhi` (`encode`: the materials' pipelines made from their descriptions, the stencil prepared per step, each draw's view, groups, buffers and spans), the view's uniforms (`view`), vector tiles (`tiles`: a tile's buffers uploaded at the frame's upload step, `ReadyTile`, `UploadedTile`; a layer's draw list over its tiles in view each frame, `list_draws`, its sublayers' rules and uniform slots from the camera's values, `TileFrame`, `SublayerSlots`), decoded meshes (`meshes`: a model's or a 3D tile's primitives uploaded, `ReadyPrimitive`, `UploadedMesh`, its points and morph targets; their vertices as the GPU takes them, `meshes::vertices`: f32 or quantized in a tile's box, 16-bit indices where they fit, skins), a model drawn at many instances (`models`: `DrawnModel`, its instances' buffer and how an instance is packed in it, `pack_instance`, its palette posed from its clip, its draw list), their images (`images`: decoded ones compressed in BC1 or ETC1 or RGBA8 mipmapped, KTX2 transcoded, levels a worker transcoded), a tiled source's Mercator page table (`pages`: its texture array of fixed slots, `Pool`, a Web Mercator tile a slot with its fade-in and the changes its readers follow; what a slot gives a tile drawn and its stand-in, `Sample`; the deepest tile loaded over each cell of an extent, `table`; the rows of it a draped 3D tile reads, `drape_rows`), the picking pass (`picking`: drawn into a block around the cursor on any backend, its pixels read back a frame or two later, the nearest feature in the radius, at most 8 requests in flight, each keeping its layers' numbering per node from the frame that drew it); and a vector tile's features' styles (`isard-data::style`) packed into the texels its shaders read |
| `shaders` | every WGSL module the backends make (`Shader`), one source for wgpu and Metal, the `.wgsl` files beside it; an application's uniforms laid out as WGSL lays them (`inputs`) |
| `spatial` | the `SpatialTree`: the one tree of every hierarchical source, in columns with `u32` indices (bounding spheres, geometric errors, parents, blocks of children) ready for the GPU, its free slots reused, and the content of each node in one more column (`SpatialTree<C>`, `content[node]`) |
| `streaming` | the traversal of a `SpatialTree` by error on screen, generic over its `Source` (the children it computes) and its `View` (a node's error on screen): the nodes wanted (hysteresis, at most 400), those drawn while others load (a loaded ancestor, the finer ones drawn before), the requests made once wanted long enough, cancelled once unwanted, asked again after a failure, the contents kept out of view within a budget in bytes, the branches left long ago pruned, a node with nothing there (`missing`) standing in by its nearest ancestor; `Streaming<C>` takes the content of a node on `loaded`, lets it go on `unload` and hands it back in `Work::released`, and `show_loaded` shows what is loaded; `tiling` the nodes that cover the view without overlapping. What a source asks besides, its `Policy`, all off by default (the rasters set it all): loaded descendants standing in for a node loading (`replacing_levels`, `REPLACING_LEVELS`), a cap on the contents held (`max_contents`, a pool of fixed slots), coarse covers asked first (`cover_levels`, `COVER_LEVELS`), the server's pace followed (`throttle`, `throttled`), nodes kept besides the view (`keep`) |

The backends walk the graph on their API today (`legacy/crates/renderers/wgpu`'s `render::draw`,
`legacy/crates/renderers/metal`'s `draw`): the frame function that drives both comes to `renderer` with the vector
tiles' renderer (slice 5 of the migration).

Features: `animation` (the rig read, else a model at rest), `draco`, `ktx2` (in the browser, each its own module:
[`bindings/draco`](../../../bindings/draco/), [`bindings/ktx2`](../../../bindings/ktx2/)). COLLADA is read with
`quick-xml` (without its encodings: COLLADA is UTF-8), the reader that streams events with the least code; in the
browser it is its own module too, [`bindings/collada`](../../../bindings/collada/), so that the 3D Tiles module does
not carry it. Its other modules (the rest of `scene`
and of `renderer`, `time`, and the other generic formats: SQLite) come here as they are ported: see
[the target architecture](../../../docs/contribute/target.md).
