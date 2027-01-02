# The life of a tile

Almost everything isard shows comes in tiles: images, relief, vector tiles, buildings, point clouds. They all follow
the same five steps and are kept in the same structure. This page gives both, then the file to open at each step.

## How the tiles are kept

```
GeoMap                    the map the application holds
 └─ Layer                 a raster, the relief, vector tiles, 3D Tiles, a point cloud
     └─ Streaming         chooses what to load, what to keep and what to let go
         └─ SpatialTree   the tree of the layer's tiles
             ├─ key                which tile (its level, column and row, for a map's tiles)
             ├─ bounds             where it is: a sphere
             ├─ error              how far it is from the full detail, in metres
             ├─ parent, children   its place in the tree
             └─ content            what is loaded for it, or nothing
```

`SpatialTree` (`crates/technique/graphic-engine/src/spatial.rs`) is stored in columns: one array of keys, one of bounds,
one of errors, and a tile is a number, its place in each of them. Going through the tree creates no object per tile.

`Streaming` (`crates/technique/graphic-engine/src/streaming.rs`) is the only code that chooses tiles in it. A layer may
still read the tree, to find a tile's parent for instance. The tree and the streaming are the same code for every layer;
the content is not: a tile's place in the array of images for a raster or the relief, buffers on the GPU for the others.

## The five steps

1. **Choose.** When the view or the tree has changed, the streaming goes down the tree: a tile whose error is too large
   on the screen is replaced by its children (or, in some 3D Tiles and point clouds, completed by them). It gives the
   tiles to draw and the tiles missing.
2. **Ask.** The layer asks for the missing ones.
3. **Decode.** The bytes are turned into what the GPU takes. In a browser, an image is decoded by the browser itself;
   vector tiles, 3D Tiles, point clouds and the tiles of a COG or NITF file are read by a worker. The relief's altitudes
   are worked out on the page's thread, from the image or the grid received.
4. **Store.** The result goes to the GPU, a few tiles a frame, and becomes the tile's content.
5. **Draw.** The layer lists what to draw (`DrawList`), and the frame sends the lists to the GPU.

While a tile is missing, its parent or its children are drawn in its place.

## The file to open

Paths are from `crates/domain/layers/src/`, except those that start with `renderer/`, which are from
`crates/technique/graphic-engine/src/`.

| | Raster | Relief | Vector tiles | 3D Tiles | Point cloud |
|---|---|---|---|---|---|
| **Choose** | `xyz/tiles.rs` | `xyz/tiles.rs` | `vector_tiles/loading.rs` | `city/tiles3d/layer.rs` | `lidar/layer.rs` |
| **Ask** | `xyz/layer.rs` | `xyz/layer.rs` | `vector_tiles/loading.rs` | `city/tiles3d/layer/requests.rs` | `lidar/layer/requests.rs` |
| **Decode** | the browser (a worker for a COG or NITF file) | `relief/layer.rs` | `vector_tiles/task.rs` | `city/tiles3d/task.rs` | `lidar/task.rs` |
| **Store** | `xyz/layer.rs` | `xyz/layer.rs` | `vector_tiles/loading.rs` | `city/tiles3d/layer/requests.rs` | `lidar/layer/requests.rs` |
| **Draw** | `renderer/ground.rs` | `renderer/ground.rs` | `vector_tiles/drawn.rs` | `city/tiles3d/layer/draw.rs` | `lidar/layer/draw.rs` |

A raster shown alone is drawn straight from its tiles. When several are shown together, when vector tiles are drawn over
it or when a mask cuts it, all are first drawn into one image for each tile of the ground (`renderer/ground_pages.rs`),
and the ground is drawn from these images.

The relief is a raster whose pixels are altitudes, so it shares the raster's files and adds only how altitudes are read.

Two parts of the road are shared:

- **the frame**, by all the layers: `crates/domain/layers/src/layered_map/frame.rs` runs the steps in order, and
  `crates/technique/graphic-engine/src/renderer/frame.rs` draws the lists;
- **to a worker and back**, by the vector tiles, the 3D Tiles and the point clouds:
  `crates/systems/system/src/web/tasks.rs`, then, in `packages/typescript/src/`, `decoding/task-pool.ts` (the page) and
  `decoding/task-runner.ts` (the worker). The tiles of a COG or NITF file take only the TypeScript part.

## Where vector tiles differ

Their road is longer, for two reasons:

- the worker also applies the style and cuts the shapes into triangles (`vector_tiles/styles.rs`,
  `vector_tiles/geometry.rs`);
- they are drawn in two ways: their fills and lines into the images of the ground, over the rasters, so that they lie on
  the relief; their buildings and circles in the frame, as the other layers.

Their state is also in two places, `vector_tiles/loading.rs` (the style and the requests) and `vector_tiles/drawn.rs`
(the tree and what is drawn), where the other layers have one. It is to be brought together.

## To go further

- The functions called, one by one, for a vector tile: [the architecture](../architecture.md#a-tile).
- Why one tree, one traversal and these budgets: [the decisions](./decisions.md#one-tree-one-traversal).
