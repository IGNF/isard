# isard-lidar

> **LiDAR and other point clouds without the GPU or I/O: COPC, EPT, Potree.** COPC (Cloud Optimized Point Cloud) is a LAZ 1.4 file whose points are
> grouped in the nodes of an octree. Each node is a LAZ chunk, read by an HTTP range request.

```mermaid
flowchart LR
  head["the file's head<br/>(range request)"] --> las["las<br/>header · VLRs · WKT"]
  las --> copc["copc<br/>info · hierarchy pages · octree"]
  copc --> traversal["traversal<br/>nodes to draw and load,<br/>within a point budget"]
  traversal -->|"chunks to load<br/>(range requests)"| worker
  subgraph worker["decoding worker: isard_points_bg.wasm"]
    laz["laz<br/>decompression"] --> frame["frame<br/>file CRS → ECEF"] --> points["points<br/>GPU vertices"]
  end
  points --> upload["renderers/wgpu uploads"]
```

```sh
cargo test -p isard-lidar     # the unit tests, on the files of data/
```

## What is where

| Module | |
|---|---|
| `las` | the LAS 1.4 header and its variable length records (the COPC info, the LAZ items, the WKT of the CRS) |
| `copc` | the COPC info, the hierarchy pages and the octree they describe, loaded page by page |
| `traversal` | the nodes to draw and to load for a view, by screen-space error within a point budget; one octree per file, for a cloud of many files |
| `frame` | the file's coordinates (its CRS) to ECEF offsets, through a grid of positions computed exactly |
| `points` | the records of a chunk to the GPU's vertices |
| `stream` | what the engines' point cloud layers share apart from the GPU: the style, the rate of the requests, the nodes' grids |
| `style` | the default classes (ASPRS, LiDAR HD) and ramp of the altitudes, the textures drawn from them; the browser's and the native engine's, the page's tables checked against them (`tests/style.rs`) |
| `laz` (feature `laz`) | the LAZ decompression of a chunk, by the `laz` crate |
| `decode` (feature `laz`) | a node's points decoded to vertices: a COPC chunk, a LAS or LAZ file, a Potree node; the browser's workers' (through `module`) and the native engine's decoding threads', one implementation |
| `module` (feature `module`) | the entry point of the point cloud module (`isard_points_bg.wasm`), run by the decoding workers |

## Why the LAZ decoder is apart

The engine holds all of this crate except the LAZ decoder. The decoder is a module of its own, which the decoding
workers download with the first point cloud, so the engines do not grow by it.

Fuzzed in [`fuzz/`](../../../fuzz/README.md): `copc`.

## Its place, and why

- **A crate of its own** because the LAZ decoder is a WebAssembly module of its own, downloaded by the decoding
  workers with the first point cloud only: a map without one never loads it. It was `isard-pointcloud` until #526,
  named now as the trade that owns it (the IGN's LiDAR HD among others); its modules keep their names
  (`isard_points_bg.wasm`, `isard_potree_bg.wasm`).
- **What it uses.** `isard-core` (the camera, the tiles' loading state) and `isard-geodesy` (a file's CRS to ECEF);
  [`isard-tiles3d`](../tiles3d/) uses its vertices for the pnts tiles.
- **Pure: no GPU, no browser, no I/O.** wasm-bindgen only behind the `module` feature (`scripts/lint/dependency-rule.ts`).
- **Cargo's layout.** `src/`: the code, each module's unit tests inline at its end; `data/`: the files they read
  (COPC headers and chunks of Paris and Autzen, EPT and Potree hierarchies), the fuzzer's seeds too.

The trades and the rules for the whole repository: [where the domain code lives](../../../docs/contribute/domain.md).
