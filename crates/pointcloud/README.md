# isard-pointcloud

> **COPC point clouds without the GPU or I/O.** COPC (Cloud Optimized Point Cloud) is a LAZ 1.4 file whose points are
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
  points --> upload["engine-wgpu uploads"]
```

```sh
cargo test -p isard-pointcloud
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
| `laz` (feature `laz`) | the LAZ decompression of a chunk, by the `laz` crate |
| `module` (feature `module`) | the entry point of the point cloud module (`isard_points_bg.wasm`), run by the decoding workers |

## Why the LAZ decoder is apart

The engine holds all of this crate except the LAZ decoder. The decoder is a module of its own, which the decoding
workers download with the first point cloud, so the engines do not grow by it.

Fuzzed in [`fuzz/`](../../fuzz/README.md): `copc`.
