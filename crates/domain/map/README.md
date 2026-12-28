# isard-map

> **The map, pure.** No GPU API, no browser, no I/O. For now its camera (where it looks, the view of a frame it makes), its
> navigation (the gestures, keys and wheel, the flights, the application's camera requests, the camera methods the SDKs
> are generated from: one implementation for the page, the native app and the Metal window) and its time (the dates the
> files and the features give, the step of a series shown at a time, the map's clock, the sun's position) and its
> layers' drawing order (the labels kept over the others); the layers themselves join it with the slices that port
> them ([the target architecture](../../../docs/contribute/target.md)).

```mermaid
flowchart LR
  camera["isard-map::camera<br/>state · Pose · view · globe · flat views · fit · tiles"]
  navigation["isard-map::navigation<br/>controls · flight · requests · api"]
  navigation --> camera
  camera --> engine["isard-layers, isard-bindings-engine, the native app<br/>the view of each frame, its uniforms"]
  navigation --> sdk2["the SDKs and the apps<br/>the camera methods, generated from api"]
  time["isard-map::time<br/>dates · steps · clock · sun"]
  time --> weather["the weather crate<br/>a GRIB2 or NetCDF file's times"]
  time --> sdk["isard_map_bg.wasm (bindings/map)<br/>GeoMap's clock, sunPosition, a raster's {time}"]
  time --> native["the native app<br/>its sun at a date"]
  layers["isard-map::map::layers<br/>Layers · Rank · Layer"]
  layers --> engine
  layers --> sdk
```

```sh
cargo test -p isard-map     # the unit tests, and the references (tests/: PROJ, ecCodes and cftime, NREL's SPA, the TypeScript clock and layer order)
```

| Module | |
|---|---|
| `map` | the map kept across a page's engines (`Map`): its layers, its clock, its sun; `map::api` declares its settings (the background), its methods of time (`setTime`, `play`, `setSun`…) and its description's keys (`DescriptionKey`: the SDK's `MapDescription` and its JSON Schema) the SDKs are generated from; what changes from one description to the next stays in the SDK's TypeScript (`map/description-state.ts`) until the layers' and the scene's options are held here: read from the page's objects through js-sys, it made `setSpec` three times slower |
| `map::layers` | the layers in their drawing order, each with its id (`Layers`), the application's labels over all and a basemap's kept on top of the layers added after them (`Rank`), what a layer removed tells the others (`Layer::forget`); the page keeps one across its engines (`MapModel`), the map holds one (`Map`) |
| `map::layer` | what a layer is to the map (`Layer`): `update`, the lists it writes in the frame's scene (`lists`), `pickable`, its tiles counted and unloaded, `frame_drawn` |
| `map::update` | the map's loop of a frame (`Map::update`): the relief, the raster layers composed on the ground, the other layers in their order; what it asks its host meanwhile (`FrameHooks`) |
| `map::pick`, `map::masks` | the layers a picking pass draws and the feature its pixels answer; the masks a layer of polygons or the data cut in a raster's tiles |
| `map::host` | what a layer loading its own data asks of the application holding the map (`LayerHost`): its clock, a frame, its console |
| `report` | what `GeoMap.report` recorded, read (`Recording`, `Analysis`): the frames, the GPU's time by part, the requests by server, the causes of slowness and what holds the map back |
| `camera` | the camera as the page sets it (`MapLibre`'s center, zoom, pitch, bearing; viewport, zoom bounds, globe, flat view, orthographic, body, elevation) and `clamp`, its limits; `TILE_SIZE`, `MAX_PITCH`, the globe's zooms |
| `camera::frames` | the view of a frame (`View`): its matrices, the local frame in pixels round the center, ECEF and east-north-up frames placed in it, what the horizon hides, the world's copies |
| `camera::globe` | the sphere of a view, its blend into the Mercator plane between zooms 5 and 7, put off under a tilted camera |
| `camera::plane`, `conic`, `transverse` | the flat views of a projected CRS (Lambert-93, a UTM zone…): a plane round the view's center and its series for the GPU, placed by `isard_geodesy::projection`, checked against PROJ (`tests/proj.rs`) |
| `camera::first_person` | the view from an eye standing above the center (a street-level view) |
| `camera::tiles` | the tiles in view the camera measures (`TileMeasure`, `StreamedTiles`), a tile's key in a streaming tree (`tile_key`, `key_tile`) and the relief's tops (`ReliefTops`) |
| `camera::volumes` | the bounding volumes of a tree that is not one of Web Mercator tiles (a 3D Tiles tileset, a point cloud's octrees) as a view sees them: sphere and oriented box kept in the frustum and before the horizon, error on screen, order of loading (`View::measure_volume`, `StreamedVolumes`, a volume read by key from the source, borrowed or measured by value); the nodes near the middle of the screen first (`foveal`, as Potree orders a point cloud's nodes); a focus box refined to the finest, first (`Focus`) |
| `camera::eyes` | the map in an immersive session (`WebXR`): the view of each eye, the view along a controller's ray, and the rays drawn over an eye |
| `camera::sunlight` | the sun as a frame's shadows and night take it: its direction, the colors of its light and of the shadows, the view along its rays the shadows' depth is drawn with |
| `camera::ground` | rays through screen points, where they meet the surface, the ground a point stands over, the screen's footprint |
| `camera::pose` | `Pose`: where the camera stands (center, zoom, pitch, bearing), the value flights and requests carry |
| `camera::interactions` | the effect of a pan, of a zoom at a point, of settling on finer relief |
| `camera::fit` | the camera framing a box on the ground or in space, with margins |
| `camera::clearance` | the eye kept above the ground |
| `camera::uniforms` | the view's uniforms the renderer reads (`isard_graphic_engine::renderer::view::ViewUniforms`): the renderer knows no camera |
| `ground` | the `Ground` trait: the relief's altitude under a point, implemented by the relief's layer, asked by the camera and its navigation |
| `ground::kept` | the copy of each elevation tile kept on the CPU (`KeptTile`: 32² means, 8² lowest and highest) and what the map reads of them (`KeptAltitudes`: `altitude`, `height_range`, `tops`, `ancestor_heights`) |
| `ground::pyramid` | a raster's tiles as the quadtree `graphic-engine::streaming` traverses (`XyzSource`: four children a tile down to the deepest level, content from the first level, a level's error its size over 362 pixels, `RASTER_PIXELS`); a raster tile as a node (`tile_node`; its key in the tree, `camera::tiles::tile_key`, is shared with the vector tiles and the point clouds' index) |
| `ground::tiles` | the tiles of the ground drawn alone, under the layers drawn on it (`GroundTiles`: streamed as a raster's, levels 0 to 20 at 362 pixels, with no content; checked against `tests/fixtures/ground-tiles-in-view.json`), how the renderer's ground places them in a view (`ground_view`), the relief round a viewshed's observers drawn where the frame's does not cover them (`draw_around`; the ground's draws checked against `ground-draws.json` in `isard-layers`) |
| `navigation` | the camera's state without a GPU (`Navigation`): who placed it, what its eye does not go through, the user's grab and pivot, the relief it follows, a flight's destination preloaded |
| `navigation::controls` | the gestures, keys and wheel: their rates and what two fingers, the street-level drag and wheel do, from raw values (pixels, lines or notches, Shift, the fingers' moves) handed over by the page, the native app and the Metal window; checked against `data/camera-trajectories.json` (`tests/controls.rs`) |
| `navigation::flight` | `easeTo`, `flyTo` and the street-level flight, stepped by the engine's frame |
| `navigation::requests` | the application's camera requests (`setCamera`, `easeTo`, `flyTo`, `fitBounds`), read once a frame |
| `navigation::api` | the camera methods and their option types, declared for the generator: `map.api.ts`, the Python methods and the option interfaces come from it |
| `time::dates` | civil dates to milliseconds since 1970 and back, a CF time's units (`hours since 2026-10-22 00:00:00`), the date in a feature's property, checked against ecCodes, cftime, UDUNITS and `Date.parse` (`tests/dates.rs`) |
| `time::feature_time` | the features shown by the dates in their properties (`FeatureTime`: the `time` of the feature layers, the extrusions and 3D Tiles): when each one stands |
| `time::steps` | a series of dates sorted: the step at or before a time, the next one, the two around it |
| `time::clock` | the map's clock: set by hand, running at a speed over a range (looping or not), or from step to step, each held a while; moved forward by `advance(now)` with the frames' time, checked against the TypeScript clock it replaced (`tests/clock.rs`) |
| `time::sun` | the sun's azimuth and altitude at a place and time (within 0.05° of NREL's SPA from 1950 to 2050, `tests/sun.rs`), the night under it, the light the map draws from them (`Sun::light`) |

Times are milliseconds since 1970 (UTC) in an `f64`, as JavaScript's `Date` keeps them: nothing to convert at the
boundary, a tenth of a microsecond of precision.

## Dependencies

`isard-map` is of the domain level: it may import the technique and the systems. It imports `isard-geodesy` (Web
Mercator, the bodies, the projections of the flat views), `isard-graphic-engine` (the uniforms' layout, the
field of view, the frame's lists) and `isard-rhi` (the GPU's memory port the layers write through), `serde_json` in its tests. It is pure like the other domain crates (`scripts/lint/dependency-rule.ts`),
so the same code runs in the page, in the native app and in the command line. It is imported by `isard-layers` and `isard-analysis` (the camera, its views, the tiles in view), by the renderer on wgpu (the camera, the navigation), by `isard-tools` (the CF dates of a file's times, the camera), by the map module `isard-bindings-map` (`bindings/map`, which exposes
it to JavaScript) and by the native app (its sun, its camera and its keys). Nothing of the engine or the renderer is imported here: they ask the
map for the time and the sun, the map never asks them for anything.

## Layout

`src/lib.rs` holds only the module list; each trade of the map is a folder of its own (`camera/`, `navigation/`,
`time/`), so that a team changes the clock or the sun without reading the rest. Inside `camera/`, `navigation/` and
`time/` one file holds one notion (`dates`, `steps`, `clock`, `sun`; `globe`, `fit`, `ground`…), its unit tests inline
at the end. The tests that compare with an external reference are in `tests/` and go through the public API only; their
reference cases are the repository's (`tests/fixtures/`), shared with the SDK's tests.
