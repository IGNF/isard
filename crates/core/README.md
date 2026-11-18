# isard-core

> **Where things are, and what the GPU gets from them.** No GPU, no browser, no I/O: the engine and the format crates
> stand on it, and all of it is tested natively. The domain computations it places things by (the bodies'
> ellipsoids, the geoid, the projections) are [`isard-geodesy`](../geodesy/)'s.

```mermaid
flowchart LR
  page["The page's data<br/>camera, GeoJSON, labels, styles"] --> core
  subgraph core["isard-core (f64)"]
    view["view<br/>camera · tiles in view · sun"]
    mesh["mesh<br/>triangles · pieces · points"]
    symbols["symbols + collision<br/>labels placed"]
  end
  geodesy["isard-geodesy<br/>ellipsoids · geoid · projections"] --> core
  core --> gpu["engine-wgpu<br/>f32 relative to the camera"]
  core --> workers["its tessellation module (feature module),<br/>in the basemap workers"]
```

```sh
cargo test -p isard-core      # the tests
cargo bench -p isard-core     # the benchmarks
```

## What is where

### Seeing: the camera and the view

| Module | |
|---|---|
| `view::camera` | the perspective camera, with MapLibre's conventions (center, zoom, pitch, bearing); the globe and the plane, the flat views of a projected CRS (`PlaneFrame`: a conic or transverse plane round the view's center, its series for the GPU, placed by `isard_geodesy::projection`), first person, the gestures; the view of a frame (`View`) |
| `view::tiles` | the tiles in view: a quadtree walk against the frustum and the horizon, finer near the eye, coarser toward the horizon |
| `view::page` | the page table of a tile pool: the deepest loaded tile over each cell, for the layers draped on the relief |
| `view::anchor` | where the layers over the ground are anchored: f32 offsets from an origin of their own, the camera's in two parts (exact near it) |
| `view::sun` | the sun over the local frame: its direction, the colors of its light and shadows, the view its shadow map is drawn with |
| `view::cube` | the six views of a cube round a point (the viewshed's, a probe looking down) |

### Geometry for the GPU

| Module | |
|---|---|
| `mesh::shapes` | polygons as triangles (earcut, holes), cut along a Mercator grid, as prisms for the shadow volumes over the relief; extrusions |
| `mesh::pieces` | lines and network edges as straight pieces sorted by grid square, the squares in view |
| `mesh::points` | the circle layers' points: two-part offsets, sorted by grid square |
| `mesh::vector_tiles` | a vector tile's fills, lines and buildings ready for the GPU, sublayer by sublayer (run by the engine, or by the tessellation module in the workers: `module`, feature `module`) |
| `mesh::vector_layer` | what a layer of vector tiles drawn as geometry keeps: its sublayers, their prisms over the relief |
| `mesh::network` | the network layers' style, costs and levels of detail |

### Labels, styles, picking

| Module | |
|---|---|
| `symbols` | the labels of the symbol layers: built from the page's arrays (`build`), placed each frame and faded (`placement`) |
| `collision` | label placement: screen boxes taken in priority order, as MapLibre's collision |
| `style` | the feature layers' styles: the floats per feature, their texels, the zoom stops |
| `pick` | what is under a screen point, from the pixels of a picking pass read back around it |

### What the layers share

| Module | |
|---|---|
| `loading` | the loading state of the tiles of the layers loaded by tree (3D Tiles, point clouds), its counts kept as the states change, the requests of a frame; the GPU memory budget those layers share, and what to unload past it |
| `raster` | the raster tiles' bookkeeping: which tile is in which slot of a pool (`cache`), what arrives in a tile made ready for it (`data`) |
| `flow` | the particles of the flow layers (wind, currents) carried by a field of velocities |
| `models` | the instances of a model layer: where and how each stands |
| `panorama` | street-level panoramas: their cameras' positions, attitudes and calibrations |
| `viewshed` | what can be seen from points: the observers, their cubes of depths, their cones |

## One rule: f64 here, f32 on the GPU

Positions stay in f64 everywhere in this crate. The engine turns them into f32 relative to the camera only when it
uploads them: centimetres at any zoom.
