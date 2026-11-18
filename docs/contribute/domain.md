# Where the domain code lives

A question of geodesy, projections or labels usually has three answers in the repository: the computation, in a pure
crate (`crates/core` or a format's crate, tested natively); the drawing, in the engine (`crates/engine-wgpu/src`,
mostly `render/`); and the API and the data, in the package (`packages/typescript/src`). This page lists them by
subject. The [architecture](../architecture) says how the three talk.

## By subject

### Geodesy and the geoid

| | Files |
|---|---|
| Computation | `crates/core/src/body/geodesy.rs` (the bodies' ellipsoids: WGS 84, the Moon, Mars; ECEF to longitude, latitude and height, the east-north-up axes), `crates/core/src/body/geoid.rs` (RAF20 over mainland France, `geoid::height`), `crates/core/src/raster/data.rs` (the relief's altitudes raised to the ellipsoid) |
| Drawing | `crates/engine-wgpu/src/render/layers/raster/fetch.rs` (the relief's tiles), `render/layers/tiles3d/load.rs` (a 3D Tiles tile in altitudes raised under its anchor), `render/layers/points/copc.rs` |
| API and data | `map.ts` (`geoidHeight`), `layers/tiles3d.ts` and `layers/pointclouds.ts` (their `geoid` option), `geoplateforme.ts`; the guide: [the relief and the geoid](../guide/basemaps) |

### Projections and CRSs

| | Files |
|---|---|
| Computation | `crates/core/src/view/camera/conic.rs` (Lambert-93, the CC zones, the polar stereographic grids: `Conic`, `ConicFrame`), `crates/core/src/view/camera/transverse.rs` (the UTM zones, Krüger's series) |
| Drawing | `crates/engine-wgpu/src/render/shared/view.wgsl` (a point placed on the projection's plane: `project_up`, `isard_series_offset`), `render/shared/view.rs` |
| API and data | `data/crs.ts` (the built-in CRSs, forward and inverse, `reproject`), `projections.ts` (`isard/projections`), `basemap/grid.ts` and `basemap/resample.ts` (rasters in another grid), `basemap/regrid.ts` (vector tiles in another grid), `data/prj.ts`, `data/mgrs.ts`; the guides: [projections](../guide/projections), [Lambert-93](../guide/lambert93) |

### Orientation and the meridians' convergence

| | Files |
|---|---|
| Computation | `crates/core/src/view/camera/conic.rs` (`ConicFrame::axes`: the east and north on a conic plane, its scale), `crates/core/src/view/camera/frames.rs` (the ECEF and east-north-up frames) |
| Drawing | `crates/engine-wgpu/src/render/shared/view.wgsl` (a conic plane turned by the convergence at its center), `render/layers/models.wgsl` (`enu_at`: a model's axes turned by it) |
| API and data | `map/crs-grid.ts` (`gridNorth`: a CRS's north as a bearing, behind `map.gridNorth`), `layers/panoramas.ts` (`panoramaRotation`: a vehicle's attitude in Lambert-93 turned to true north), `data/ifc.ts` |

### Camera

| | Files |
|---|---|
| Computation | `crates/core/src/view/camera.rs` and `view/camera/` (the globe, the plane, the first person, the interactions, `fit`, the clearance over the relief), `crates/core/src/view/tiles.rs` (the tiles in view), `crates/core/src/view/anchor.rs` (positions relative to an origin, for the GPU's 32-bit floats) |
| Drawing | `crates/engine-wgpu/src/engine/camera.rs` (set, moved, following the relief), `render/shared/view.rs` (the frame's view, written once a frame) |
| API and data | `map.ts` (`getCamera`, `setCamera`, `easeTo`, `flyTo`, `fitBounds`), `ui/interaction.ts` (mouse, touch, keyboard), `util/animation.ts`, `util/geo.ts` (Web Mercator on the page and in the workers) |

### Styles and labels

| | Files |
|---|---|
| Computation | `crates/core/src/style.rs` (the floats per feature, the texels each layer keeps, the zoom stops), `crates/core/src/symbols.rs` and `symbols/` (`build.rs`, `placement.rs`, `collision.rs`: the labels laid out, placed, tested in one grid) |
| Drawing | `crates/engine-wgpu/src/render/layers/symbols.rs` and `symbols.wgsl` (glyphs from signed distance fields, icons, the fades), the shaders of each feature layer reading the style texels |
| API and data | `layers/symbols.ts`, `layers/glyphs.ts` (the text shaped), `layers/icons.ts`, `util/style-floats.ts` (what each float holds), `basemap/vectorstyle.ts` (MapLibre's style evaluated), `basemap/vectortiles/labels.ts`, `workers/basemap/labels.ts`; the pages: [styling](../layers/styling), [labels](../layers/labels) |

### Geometry

| | Files |
|---|---|
| Computation | `crates/core/src/mesh.rs` and `mesh/` (`shapes/`: polygons triangulated and cut along a grid, extruded, their roofs; `pieces.rs`: lines; `network.rs`; `points.rs`; `volumes.rs`; `vector_tiles.rs`: a vector tile's fills and lines, also run in the basemap workers as the tessellation module) |
| Drawing | `crates/engine-wgpu/src/render/layers/features/` (fills, lines, circles, volumes), `render/layers/extrusions.rs`, `render/layers/network.rs`, `render/layers/vectors.rs` and `vectors/` |
| API and data | `layers/features.ts`, `layers/extrusions.ts`, `layers/network.ts`, `layers/volumes.ts`, `layers/vectors.ts`, `workers/basemap/geometry.ts` (vector tiles cut into geometry), the formats of `data/` (`geojson.ts`, `shapefile.ts`, `kml.ts`, `gpx.ts`…) |

### 3D Tiles and point clouds

| | Files |
|---|---|
| Computation | `crates/tiles3d/src/tileset.rs` and `tileset/` (the tree, its traversal, implicit tiling, bounding volumes), `crates/tiles3d/src/decode.rs` and `decode/` (b3dm, i3dm, pnts, glb, meshopt, splats, SOG), `crates/tiles3d/src/texture.rs` (images compressed for the GPU); `crates/pointcloud/src` (`copc.rs`, `ept.rs`, `potree.rs`, `las.rs`, `laz.rs`, `traversal.rs`) |
| Drawing | `crates/engine-wgpu/src/render/layers/tiles3d.rs` and `tiles3d/` (`load.rs`: requests and uploads; `draw.rs`; `splats.rs`), `render/layers/points.rs` and `points/copc/`, `points/edl.wgsl` |
| API and data | `layers/tiles3d.ts`, `layers/pointclouds.ts`, `layers/splats.ts`, `layers/models.ts`, `decoding/loader.ts` (the tile loader), `decoding/protocol.ts`, `workers/decoder.worker.ts`; the pages: [3D Tiles](../layers/tiles3d), [point clouds](../layers/pointclouds) |

### Analyses

| | Files |
|---|---|
| Computation | `crates/core/src/analysis/viewshed.rs` (the observers, their views), `crates/core/src/analysis/sight.rs` (lines of sight) |
| Drawing | `crates/engine-wgpu/src/engine/analysis/viewshed.rs` and `viewshed/*.wgsl` (a depth cube per observer, the tint), `engine/analysis/sights.rs`, `engine/analysis/clip.rs` (the clipping volume) |
| API and data | `map/viewshed.ts`, `map/sight.ts`, `map/clip-volume.ts` |

### Panoramas

| | Files |
|---|---|
| Computation | `crates/core/src/media/panorama.rs` (the cameras, their intrinsics and distortion, their matrices), `crates/core/src/media/projector.rs` (an image thrown from where it was taken) |
| Drawing | `crates/engine-wgpu/src/engine/media/panorama.rs` and `panorama.wgsl`, `engine/media/projectors.rs`, `engine/media/images.rs` |
| API and data | `layers/panoramas.ts`, `layers/photos.ts`, `map/panorama-host.ts`, `map/projected-image.ts`, `map/video.ts`, `panoramax.ts`; the guide: [street view](../guide/streetview) |

### Weather

| | Files |
|---|---|
| Computation | `crates/grid/src` (`grib.rs`, `netcdf.rs`, `ccsds.rs`, `time.rs`: a model's files read into grids; `street.rs`: the wind round a city's buildings), `crates/core/src/flow.rs` (the particles carried by the field) |
| Drawing | `crates/engine-wgpu/src/render/layers/flow.rs` and `flow.wgsl` (the trails) |
| API and data | `grids.ts` (`map.readGrids`), `grid-module.ts`, `layers/flow.ts`, `workers/basemap/street.ts`, `basemap/vectortiles/street-wind.ts`; the page: [flows](../layers/flows) |

## Choices, and why

### The projections, twice

Lambert-93, the CC zones, UTM and the polar grids are written in Rust and in TypeScript. **Today**:
`crates/core/src/view/camera/conic.rs` and `transverse.rs` place the flat views (the camera, the plane drawn by the
GPU), `data/crs.ts` reprojects the data on the page and in the workers. Each side needs them where it runs: the
engine every frame, without a call to JavaScript; the page synchronously, on data it has not handed the engine yet,
without loading a module for it. Their agreement holds by two points copied into a Rust test
(`lambert_93_forward_and_back`, in `conic.rs`): a fix made on one side only would shift the data against the view.

**The target**: one file of reference points computed with PROJ, read by `cargo test` and by `bun test`
([#497](https://github.com/IGNF/isard/issues/497)); then the projections in one crate, the TypeScript's built-in CRSs
on it ([#499](https://github.com/IGNF/isard/issues/499), in the [architecture's directions](../architecture#directions)).

The meridians' convergence is computed in three places today: exactly on a conic plane (`ConicFrame::axes`),
numerically from any CRS (`gridNorth`, a step of the grid's north taken back to longitudes and latitudes), and by a
spherical formula for the panoramas in Lambert-93 (`panoramaRotation`: sin(46.5°) · (3° − longitude)). #499 brings
them to the one crate.

### The geoid's coverage

**Today**: `crates/core/src/body/geoid.rs` holds RAF20 for mainland France (every fourth node, within 0.33 m of the
full grid, its edge value held a degree past the grid then faded to 0 over three), and 0 elsewhere. The IGN's relief
gives altitudes (NGF-IGN69), 3D Tiles and GPS ellipsoidal heights: the geoid's height, some 45 to 50 m in France,
puts both on one surface. In the overseas territories (the Antilles, French Guiana, Réunion, Mayotte, Saint Pierre and
Miquelon) the altitudes are not raised yet, so a relief in altitudes and ellipsoidal heights stand apart there by the
local geoid's height.

**In progress**: the IGN's overseas grids, `geoid::height` choosing the grid by place
([#498](https://github.com/IGNF/isard/issues/498)).
