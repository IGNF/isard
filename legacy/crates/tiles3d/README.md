# isard-tiles3d

> **3D Tiles without the GPU or I/O**: the tileset tree and its traversal for a view, and the module the decoding
> workers run. The tiles' contents (b3dm, i3dm, cmpt, pnts, glb, SOG, the features' properties) are read in
> `isard_layers::city::tiles3d`, slice 20 of the migration: this crate keeps what is left to port.

```mermaid
flowchart LR
  json["tileset.json<br/>subtrees"] --> tree
  subgraph engine["engine (main thread)"]
    tree["tileset::Tree"] --> traversal["traversal<br/>screen-space error,<br/>memory budget"]
    traversal --> state["isard_core::loading<br/>loading · ready · unloaded"]
  end
  traversal -->|tiles to load| fetch["fetch .glb / .b3dm / .pnts"]
  fetch --> module
  subgraph worker["decoding worker: isard_tiles3d_bg.wasm"]
    module["module<br/>entry points"] --> content["isard_layers::city::tiles3d::content"]
  end
  content --> upload["renderers/wgpu uploads"]
```

```sh
cargo test -p isard-tiles3d      # the unit tests
cargo test -p isard-tiles3d --features native   # tests/uploads.rs: the meshes and images the graphic engine uploads,
                                                # from isard-layers' contents, against tests/fixtures/mesh-uploads.json
cargo bench -p isard-tiles3d     # the benchmarks
```

## What is where

| Module | |
|---|---|
| `tileset` | the tileset JSON (`json`), the bounding volumes (`volume`), implicit tiling and its subtrees (`implicit`), the traversal by screen-space error within a memory budget (`traversal`) |
| `fade` | a layer's changes of level faded in and out (`loading: 'smooth'`) |
| `js` (feature `js`) | what the engines and the module read and make in JavaScript: the features' properties as JavaScript |
| `module` (feature `module`) | the 3D Tiles module (`isard_tiles3d_bg.wasm`) the decoding workers run; with `sog` too, the SOG module (`isard_sog_bg.wasm`) |

The contents (the containers, `RTC_CENTER` and the root matrix, the features' metadata, SOG, the points' and splats' vertices) are read by `isard_layers::city::tiles3d`, the glTF by `isard-graphic-engine::formats`: the module only exports them to the workers.

Draco geometry and KTX2 textures are decoded by `isard-graphic-engine::formats` (`draco`, `ktx2`), in the workers' modules on the page and here natively.

## Safe on any input

Every size and offset read from a file is checked first: a malformed tile is an error, never a panic. Fuzzed in
[`fuzz/`](../../../fuzz/README.md): `decode` (isard-layers' contents), `meshopt`, `pnts`, `subtree`, `tileset`, `sog`.

## Its place, and why

- **A crate of its own** because its decoders are WebAssembly modules of their own (`isard_tiles3d_bg.wasm`,
  `isard_sog_bg.wasm`), downloaded by the decoding workers with the first tile only. 3D Tiles is a format several
  trades stream (the city's buildings, photogrammetric meshes, splats, point clouds in pnts), so the crate keeps the
  format's name rather than one trade's.
- **What it uses.** `isard-core` (the camera, the tiles' loading state), `isard-geodesy` (tiles placed on the body),
  `isard-layers` (the contents it exports).
- **Pure: no GPU, no browser, no I/O.** wasm-bindgen and js-sys only behind the `module` and `js` features
  (`scripts/lint/dependency-rule.ts`).
- **Cargo's layout.** `src/`: the code, each module's unit tests inline at its end; `benches/`: the benchmarks;
  `tests/`: the uploads' characterization (`tests/uploads.rs`). Its dev-dependencies are `isard-rhi` (a memory without a GPU
  that records the uploads) and `isard-graphic-engine` (the uploads themselves).

The trades and the rules for the whole repository: [where the domain code lives](../../../docs/contribute/domain.md).
