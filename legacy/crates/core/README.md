# isard-core

> **What is left of the former core.** What a raster layer's mask leaves of a tile (`raster::mask`: pure, no GPU, no
> I/O), used by the engine and the scene until the rasters move to `isard-layers` (slice 15). Everything else is in
> [`crates/`](../../../crates/): the camera and the sun's light in `isard-map`, the shapes and the draws in
> `isard-graphic-engine`, the layers in `isard-layers`.

```sh
cargo test -p isard-core
```
