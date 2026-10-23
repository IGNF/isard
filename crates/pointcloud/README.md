# isard-pointcloud

COPC point clouds (Cloud Optimized Point Cloud: a LAZ 1.4 file whose points are grouped in the nodes of an octree,
each node a LAZ chunk read by an HTTP range request), without WebGL nor I/O. Tested natively
(`cargo test -p isard-pointcloud`).

| Module | |
|---|---|
| `las` | the LAS 1.4 header and its variable length records (the COPC info, the LAZ items, the WKT of the CRS) |
| `copc` | the COPC info, the hierarchy pages and the octree they describe, loaded page by page |
| `traversal` | the nodes to draw and to load for a view, by screen-space error within a point budget |
| `frame` | the file's coordinates (its CRS) to ECEF offsets, through a grid of positions computed exactly |
| `points` | the records of a chunk to the GPU's vertices |
| `laz` (feature `laz`) | the LAZ decompression of a chunk, by the `laz` crate |
| `module` (feature `module`) | the entry point of the point cloud module (`isard_points_bg.wasm`), run by the decoding workers |

The engine holds all of it but the LAZ decoder: that one is a module of its own, downloaded by the decoding workers
with the first point cloud, so the engines do not grow by it. Fuzzed: `fuzz/fuzz_targets/copc.rs`.
