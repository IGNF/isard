# isard-tiles3d

> **3D Tiles without the GPU or I/O**: the tileset tree, its traversal for a view, and the decoding of the tiles into
> meshes the engine uploads as they are. The decoding workers run the decoding, and the engine holds the tree.

```mermaid
flowchart LR
  json["tileset.json<br/>subtrees"] --> tree
  subgraph engine["engine (main thread)"]
    tree["tileset::Tree"] --> traversal["traversal<br/>screen-space error,<br/>memory budget"]
    traversal --> state["isard_core::loading<br/>loading · ready · unloaded"]
  end
  traversal -->|tiles to load| fetch["fetch .glb / .b3dm / .pnts"]
  fetch --> decode
  subgraph worker["decoding worker: isard_tiles3d_bg.wasm"]
    decode["decode<br/>b3dm · pnts · i3dm · cmpt ·<br/>metadata · sog"] --> vertices["vertices<br/>as the GPU takes them"]
  end
  draco["glTF, meshopt, Draco, KTX2<br/>(isard-graphic-engine::formats)"] -.-> decode
  vertices --> upload["renderers/wgpu uploads"]
```

```sh
cargo test -p isard-tiles3d      # the unit tests, on the tiles of data/
cargo test -p isard-tiles3d --features native   # tests/uploads.rs: the meshes and images the graphic engine uploads,
                                                # against tests/fixtures/mesh-uploads.json
cargo bench -p isard-tiles3d     # the benchmarks
```

## What is where

| Module | |
|---|---|
| `tileset` | the tileset JSON (`json`), the bounding volumes (`volume`), implicit tiling and its subtrees (`implicit`), the traversal by screen-space error within a memory budget (`traversal`) |
| `decode` | the b3dm, pnts, i3dm and cmpt containers (`container`, `pnts`, `i3dm`), a tile's root matrix (transform, `RTC_CENTER`, y up) given to `isard_graphic_engine::formats::gltf`, which reads the glTF (primitives, accessors, meshopt, Draco, splats, animations), feature metadata (`EXT_mesh_features`, `EXT_structural_metadata`, b3dm batch tables: `metadata`), SOG splats (`sog`) |
| `vertices` | the points and splats as the GPU takes them; the back-to-front sort of a tile's splats |
| `decode::sog` (feature `sog`) | SOG files of splats (PlayCanvas's, version 2): their zip, `meta.json` and lossless WebP images (`read_sog`), the scene's box apart from its background (`splats_core`) |
| `bytes` | bounds-checked reads of little-endian data |
| `js` (feature `js`) | what the engines and the module read and make in JavaScript |
| `module` (feature `module`) | the 3D Tiles module (`isard_tiles3d_bg.wasm`) the decoding workers run; with `sog` too, the SOG module (`isard_sog_bg.wasm`) |

Draco geometry and KTX2 textures are decoded by `isard-graphic-engine::formats` (`draco`, `ktx2`), in the workers' modules on the page and here natively.

## Safe on any input

Every size and offset read from a file is checked first: a malformed tile is an error, never a panic. Fuzzed in
[`fuzz/`](../../../fuzz/README.md): `decode`, `meshopt`, `pnts`, `subtree`, `tileset`, `sog`.

## Its place, and why

- **A crate of its own** because its decoders are WebAssembly modules of their own (`isard_tiles3d_bg.wasm`,
  `isard_sog_bg.wasm`), downloaded by the decoding workers with the first tile only. 3D Tiles is a format several
  trades stream (the city's buildings, photogrammetric meshes, splats, point clouds in pnts), so the crate keeps the
  format's name rather than one trade's.
- **What it uses.** `isard-core` (the camera, the tiles' loading state), `isard-geodesy` (tiles placed on the body),
  [`isard-lidar`](../lidar/) (the points of pnts tiles).
- **Pure: no GPU, no browser, no I/O.** wasm-bindgen and js-sys only behind the `module` and `js` features
  (`scripts/lint/dependency-rule.ts`).
- **Cargo's layout.** `src/`: the code, each module's unit tests inline at its end; `benches/`: the benchmarks;
  `tests/`: the uploads' characterization (`tests/uploads.rs`); `data/`: the tiles the tests read (CesiumGS's
  samples, Lille's b3dm and glb), the fuzzer's seeds too. Its dev-dependencies are `isard-rhi` (a memory without a GPU
  that records the uploads) and `isard-graphic-engine` (the uploads themselves).

The trades and the rules for the whole repository: [where the domain code lives](../../../docs/contribute/domain.md).
