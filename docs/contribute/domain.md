# Where the domain code lives

A question of geodesy, projections or labels usually has three answers in the repository: the computation, in a pure
crate (`crates/geodesy` for the domain's, `crates/core` or a format's crate otherwise, tested natively); the drawing,
in the engine (`crates/engine-wgpu/src`, mostly `render/`); and the API and the data, in the package
(`packages/typescript/src`). The domain's computations also run before the map, in the command line (`crates/cli`).
This page lists them by subject. The [architecture](../architecture) says how they talk.

## By subject

### Geodesy and the geoid

| | Files |
|---|---|
| Computation | `crates/geodesy/src/body.rs` (the bodies' ellipsoids: WGS 84, the Moon, Mars; ECEF to longitude, latitude and height, the east-north-up axes), `crates/geodesy/src/geoid.rs` (the IGN's grids, mainland and overseas, `geoid::height`; the grids described in `data/geoid/grids.json`, read by `build.rs`), `crates/core/src/raster/data.rs` (the relief's altitudes raised to the ellipsoid) |
| Drawing | `crates/engine-wgpu/src/render/layers/raster/fetch.rs` (the relief's tiles), `render/layers/tiles3d/load.rs` (a 3D Tiles tile in altitudes raised under its anchor), `render/layers/points/copc.rs` |
| API and data | `map.ts` (`geoidHeight`), `layers/tiles3d.ts` and `layers/pointclouds.ts` (their `geoid` option), `geoplateforme.ts`; the guide: [the relief and the geoid](../guide/basemaps) |
| Before the map | `crates/cli/src/geojson.rs` and `warp.rs` (`isard heights`: a GeoJSON's or a GeoTIFF's heights) |

### Projections and CRSs

| | Files |
|---|---|
| Computation | `crates/geodesy/src/projection/conic.rs` (Lambert-93, the CC zones, the polar stereographic grids: `Conic`), `crates/geodesy/src/projection/transverse.rs` (the UTM zones and the overseas grids, Krüger's series), `crates/geodesy/src/projection.rs` (`Projection`: either, by EPSG code), `crates/geodesy/src/crs.rs` (the CRSs by name, longitudes and latitudes and Web Mercator with them); the flat views' planes round their center in `crates/core/src/view/camera/conic.rs`, `transverse.rs` (its series for the GPU) and `plane.rs` (`PlaneFrame`) |
| Drawing | `crates/engine-wgpu/src/render/shared/view.wgsl` (a point placed on the projection's plane: `project_up`, `isard_series_offset`), `render/shared/view.rs` |
| API and data | `data/crs.ts` (the CRSs: the built-in ones a facade over the geodesy module, `geodesy.ts`; forward and inverse, `forwardMany` and `inverseMany` for arrays, `reproject`), `projections.ts` (`isard/projections`), `basemap/grid.ts` and `basemap/resample.ts` (rasters in another grid), `basemap/regrid.ts` (vector tiles in another grid), `data/prj.ts`, `data/mgrs.ts`; the guides: [projections](../guide/projections), [Lambert-93](../guide/lambert93) |
| Before the map | `crates/cli/src/geojson.rs` (`isard reproject` of GeoJSON), `raster.rs` and `warp.rs` (of a GeoTIFF), `proj.rs` and `geoid_check.rs` (`isard proj-check`: `tests/fixtures/crs.json` and `geoid.json` made again with PROJ); the guide: [data prepared before the map](../guide/prepare) |

### Orientation and the meridians' convergence

| | Files |
|---|---|
| Computation | `crates/geodesy/src/projection.rs` (`convergence_and_scale`: the meridians' convergence and the scale factor of each projection), `crates/geodesy/src/orientation.rs` (`Attitude::true_north`: a vehicle's attitude turned from a grid's north), `crates/core/src/view/camera/plane.rs` (`PlaneFrame::axes`: the east and north on a flat view's plane, turned by the convergence), `crates/core/src/view/camera/frames.rs` (the ECEF and east-north-up frames placed in the view) |
| Drawing | `crates/engine-wgpu/src/render/shared/view.wgsl` (a conic plane turned by the convergence at its center), `render/layers/models.wgsl` (`enu_at`: a model's axes turned by it) |
| API and data | `map/crs-grid.ts` (`gridNorth`: a CRS's north as a bearing, behind `map.gridNorth`), `layers/panoramas.ts` (`panoramaRotation`: a vehicle's attitude in a CRS's grid turned to true north by `gridNorth`), `data/ifc.ts` |
| Before the map | `crates/cli/src/panoramas.rs` (`isard attitudes`: a vehicle's panoramas to longitudes, latitudes and true north) |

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

### The projections, once

Lambert-93, the CC zones, UTM and the polar grids are written once, in Rust: `crates/geodesy/src/projection`
([#499](https://github.com/IGNF/isard/issues/499)), on any ellipsoid. The engine places its flat views with it, the
command line reprojects files with it, and the SDK's built-in CRSs are a thin facade over it: `data/crs.ts` calls the
crate's WebAssembly module (`geodesy.ts`, `crates/geodesy/src/module.rs`), only the CRSs an application plugs (proj4)
computed elsewhere. One file of reference points made with PROJ checks them, `tests/fixtures/crs.json`
([#497](https://github.com/IGNF/isard/issues/497)): read by `cargo test` and by `bun test` (the facade, `gridNorth`),
made again by `isard proj-check`. How to change them: [changing the geodesy](./geodesy).

**Why one implementation, at the cost of a module.** Written twice, the projections drifted apart unseen (the panoramas'
convergence was 0.3 % short in the page, its metric spherical): isard is to be kept up for years by many people, a
geodesy team among them, who should find one source of truth and not need to know the page or the engine. The module
weighs 20 KB of WebAssembly gzipped (30 KB with its base64 and bindings, `isard_geodesy` in `scripts/size.ts`) where
the TypeScript formulas took 2.5 KB.

**How it stays synchronous and fast.**

- Its bytes are embedded in the package (`wasm/isard_geodesy_wasm.js`, made by the build) and compiled when the
  package is imported (`new WebAssembly.Module`, a fraction of a millisecond): no URL to resolve, no `await` before
  `getCrs`, `reproject` or `gridNorth`, nothing for a bundler to configure. A basemap worker gets the page's compiled
  module in its first message (`loadGeodesy`): its bundle leaves the bytes out.
- The bulk paths make one call for all their points, on typed arrays: `reproject` (every position of a collection
  in one array), the feature layers (a GeoJSON collection naming its CRS read as it is given, its positions made
  Mercator in one call into the arrays the engine takes, without a reprojected copy of the features: one is made only
  when the application asks for `features` or the export), GeoArrow tables (their position column converted in place),
  the point clouds' points, the vector tiles of another grid, the rasters' plans. Only single points cross one at a
  time: a coordinate shown or typed, a click, a grid's lines.
- A point's two numbers come back in the module's memory (`out`), with no allocation.

Measured before the change (2026-11-18, Chrome 137 headless, ns a point): Lambert-93 forward 29 in TypeScript
against 44 batched; inverse 500 against 374; UTM 20 N forward 206 against 166, inverse 662 against 450. The module's
inverse (Karney's Newton steps from the conformal latitude, two or three) and transverse Mercator are faster than the
TypeScript was; the conic forward, all transcendental functions, is the one path where JavaScript's `Math` was quicker.

The meridians' convergence is computed exactly by the crate (`convergence_and_scale`: θ on a cone, the derivative of
Krüger's series on a transverse plane): the flat views turn by it, the SDK's `gridNorth` returns it for a built-in CRS
(a step of the grid either side, on the ellipsoid, for one plugged), the command line turns panoramas by it.

### The geoid's coverage

`crates/geodesy/src/geoid.rs` holds the IGN's grids, described by their manifest (`data/geoid/grids.json`: a grid added or replaced without code, [changing the geodesy](./geodesy#adding-or-replacing-a-geoid-grid)): RAF20 for mainland France (every fourth node, within 0.33 m of
the full grid) and those of the Antilles, French Guiana, Réunion, Mayotte and Saint Pierre and Miquelon
([#498](https://github.com/IGNF/isard/issues/498)), each node stored as its difference from its neighbours, its edge
value held a degree past the grid then faded to 0 over three; 0 elsewhere (French Polynesia, New Caledonia, the
TAAF have no grid here). The IGN's relief gives altitudes, 3D Tiles and GPS ellipsoidal heights: the geoid's height
(some 45 to 50 m in mainland France, −40 m in the Antilles) puts both on one surface, in the map (`geoid::height`) and
before it (`isard heights`). The coverage and accuracy of each grid: [the French geoid](../guide/basemaps#the-french-geoid).
