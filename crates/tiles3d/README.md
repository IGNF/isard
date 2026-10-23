# isard-tiles3d

3D Tiles without WebGL nor I/O: the tileset tree, its traversal for a view, and the decoding of the content into
meshes the engine uploads as they are. The decoding workers run it (through the engine's module), the engine holds
the tree; tested natively (`cargo test -p isard-tiles3d`, benchmarks with `cargo bench -p isard-tiles3d`).

| Module | |
|---|---|
| `tileset` | the tileset JSON (`tileset/json`), its bounding volumes (`volume`), implicit tiling and its subtrees (`implicit`), the traversal by screen-space error within a memory budget (`traversal`) |
| `decode` | the b3dm, glb and pnts containers (`container`, `pnts`), glTF primitives and materials (`gltf`), accessors and quantization (`accessor`), meshopt (`meshopt`), feature metadata (`EXT_mesh_features`, `EXT_structural_metadata`, b3dm batch tables: `metadata`) |
| `bytes` | bounds-checked reads of little-endian data |

Draco geometry and KTX2 textures are decoded by their official modules in the workers and handed over. Every size
and offset read from a file is checked first: a malformed tile is an error, never a panic (`fuzz/`: `decode`,
`meshopt`, `pnts`, `subtree`, `tileset`).
