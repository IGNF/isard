# isard-geo

Where things are, and what the GPU gets from them, without WebGL nor I/O: the camera and its projections, the bodies
and the French geoid, the tiles in view, label placement, and the polygons and lines made ready for the GPU. Every
other crate stands on it; all of it is tested natively (`cargo test -p isard-geo`, benchmarks with
`cargo bench -p isard-geo`).

| Module | |
|---|---|
| `view::camera` | the perspective camera with `MapLibre`'s conventions (center, zoom, pitch, bearing), the globe and the plane, first person, the gestures, the view of a frame (`View`) |
| `view::tiles` | the tiles in view: a quadtree walk against the frustum and the horizon, finer near the eye, coarser toward the horizon |
| `view::page` | the page table of a tile pool: the deepest loaded tile over each cell, for the layers draped on the relief |
| `body::geodesy` | the bodies (WGS 84, the Moon, Mars): longitude, latitude and height to body-centered coordinates (ECEF, the frame of 3D Tiles), the local east-north-up axes |
| `body::geoid` | the RAF20 geoid over mainland France: NGF-IGN69 altitudes to heights above the ellipsoid (`data/raf20.bin`) |
| `mesh::shapes` | polygons as triangles (earcut, holes), cut along a Mercator grid, as prisms for the shadow volumes over the relief; extrusions |
| `mesh::pieces` | lines and network edges as straight pieces sorted by grid square, the squares in view |
| `mesh::vector_tiles` | a vector tile's fills, lines and buildings made ready for the GPU, sublayer by sublayer (run by the engine or by `tess` in the workers) |
| `collision` | label placement: screen boxes taken in priority order, as `MapLibre`'s collision |

f64 everywhere: the engine turns positions into f32 relative to the camera only when it uploads them.
