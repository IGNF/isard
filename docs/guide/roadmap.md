# Roadmap

What isard may do next. Nothing here is started, unless its **Today** says so.

## Priorities

| | Priority | What | In the engine, or in an application |
|---|---|---|---|
| <Badge type="danger" text="P1" /> | next | [The memory budget measured on a phone](#on-phones-a-memory-budget) | engine |
| <Badge type="warning" text="P2" /> | then | [A feature found by its attributes and framed](#first-what-digital-twin-applications-need) ([#176](https://github.com/IGNF/isard/issues/176)) | engine, an example |
| <Badge type="warning" text="P2" /> | then | [OGC API - Features and Tiles](#data-where-it-is-served) ([#177](https://github.com/IGNF/isard/issues/177)) | engine |
| <Badge type="warning" text="P2" /> | then | [Virtual point clouds](#data-where-it-is-served) ([#183](https://github.com/IGNF/isard/issues/183)) | engine |
| <Badge type="warning" text="P2" /> | then | [Cloud-Optimized GeoTIFF](#data-where-it-is-served) ([#184](https://github.com/IGNF/isard/issues/184)) | engine |
| <Badge type="warning" text="P2" /> | then | [Measured against iTowns on 3D data](#first-what-digital-twin-applications-need) ([#178](https://github.com/IGNF/isard/issues/178)) | the benchmark |
| <Badge type="warning" text="P2" /> | then | [Rasters draped within an area](#first-what-digital-twin-applications-need) ([#190](https://github.com/IGNF/isard/issues/190)) | engine (an application can today) |
| <Badge type="warning" text="P2" /> | then | [A performance report](#first-what-digital-twin-applications-need) ([#191](https://github.com/IGNF/isard/issues/191)) | engine, shown by an example panel |
| <Badge type="tip" text="P3" /> | later | [Several elevation sources](#first-what-digital-twin-applications-need) ([#179](https://github.com/IGNF/isard/issues/179)) | engine |
| <Badge type="tip" text="P3" /> | later | [A time for layers](#first-what-digital-twin-applications-need) ([#180](https://github.com/IGNF/isard/issues/180)) | engine |
| <Badge type="tip" text="P3" /> | later | [Objects moving along paths](#first-what-digital-twin-applications-need) ([#181](https://github.com/IGNF/isard/issues/181)) | engine, an example |
| <Badge type="tip" text="P3" /> | later | [Photos projected onto the meshes](#first-what-digital-twin-applications-need) ([#187](https://github.com/IGNF/isard/issues/187)), [video in the scene](#first-what-digital-twin-applications-need) ([#192](https://github.com/IGNF/isard/issues/192)) | engine |
| <Badge type="tip" text="P3" /> | later | [Composable effects over the frame](#first-what-digital-twin-applications-need) ([#182](https://github.com/IGNF/isard/issues/182)) | engine |
| <Badge type="info" text="P4" /> | when time allows | [Gaussian splats](#immersive-views-and-new-captures) ([#186](https://github.com/IGNF/isard/issues/186)), [WebXR](#immersive-views-and-new-captures) ([#185](https://github.com/IGNF/isard/issues/185)) | engine |
| <Badge type="info" text="P4" /> | when time allows | [The whole MapLibre style drawn as vectors](#the-whole-maplibre-style-drawn-as-vectors), [a 3D vector map to walk through](#a-3d-vector-map-to-walk-through), [Panoramax](#panoramax-s-street-level-photos), [fluids](#fluids-on-the-globe), [projections](#several-projections-on-the-globe), [smaller items](#smaller-items) | engine |

**P1**: the next work. **P2**: once P1 is done, in this order. **P3**: later. **P4**: when the others leave time. A
priority changes as needs do; within a priority, the order of the table. The items with an issue are discussed there.

Why this order: a phone must hold the map first (P1). Then what digital twin applications ask of the engine first:
finding an object and showing it, and reading the data where it is served now, the OGC APIs (the Géoplateforme's
services moving to them), the LiDAR HD's surveys (one COPC file a square kilometre) and Cloud-Optimized GeoTIFFs,
measured against iTowns on the same 3D data (P2). Time, motion and the elevations of projects come after (P3);
immersive views and the newest captures when the rest leaves time (P4).

## On phones: a memory budget <Badge type="danger" text="P1" />

iOS closes a page past about a gigabyte, its workers and what it holds on the GPU included. A map is already near it
without anything rare: Paris tilted 65° on a phone holds 640 to 715 MB at `'medium'`, over a gigabyte at `'high'`
([Devices](./devices)).

**Today.** The layers' tiles share one budget, `memory` (256 MB on a touch screen, 1024 elsewhere): the 3D Tiles'
meshes, the point clouds' nodes, the rasters' pools, the vector tiles' buffers; past it the tiles drawn least recently go, whichever their layer
([GPU memory](./devices#gpu-memory)), `map.memory()` saying what each holds. `quality` lowers the pixels, the workers
and the vector tiles kept. A phone taking its memory back makes the map again ([The GPU lost](./concepts#the-gpu-lost)),
with all it had to load again.

**Next:**

- <Badge type="danger" text="P1" /> **The budget measured on a phone**: the page kept under its limit through long
  moves over a city with its 3D Tiles, `'auto'`'s 256 MB set from it. Paris by night on an iPhone: the basemap's
  workers collected their heaps 570 times in 39 s (18 s of it), a decoded tile of the city's middle 14 MB of them; its
  coordinates now in a buffer a layer (some 5 MB) and the workers' cache counted in megabytes, the page holds some 420
  MB in iOS's simulator against 540. The iPhone's timeline again with 2.1.2: the workers' collections 4.5 s of 28 s,
  iOS's memory warnings 6 against 13; the features' properties now in buffers too (a tile some 4 MB). Next: the
  timeline with its Memory instrument.
## First: what digital twin applications need

Tools a 3D city or territory application is expected to have, as other engines' applications show them (Cesium's,
three.js's, MapLibre's). Not all of them belong in the engine: where the map's API is enough, the tool is an
application's, shown by an example; the engine adds what an application cannot do from outside.

**Today.** A drag that turns and tilts goes around what it grabbed, a roof or a mesh as the relief
(`map.setRotateAroundPointer`); `map.pickSurface` gives the point under the pointer on any layer, which the
[Measure](../examples/measure) example uses for lengths, areas (on the ground and in space: a sloping roof's
own) and heights between roofs and the ground. Trees and models are
placed from points, scaled and turned by their attributes (`addTrees`, `addModels`); a model's instances move without
loading it again (`setInstances`); an element of the page stands in 3D (`Panel`: a video, over the scene); the layers
count what they hold and the frames their time (`stats`, the `render` event), and the benchmark compares engines. 3D Tiles are colored by
their features' properties (`featureColor`: a thematic map of the buildings, read by the feature's number on the GPU). Lines
stand in space (`addLines` with `altitudeReference`: each point at its height, hidden by what stands in front of it),
as the Measure example draws its line. A raster layer is draped on the roofs, or every face, of 3D Tiles, extrusions,
a vector basemap's buildings and glTF models (`drape`: an ortho on the city, a solar potential on the roofs).

**Next**, by priority (see [Priorities](#priorities)), the engine's part first, then the applications' (each as an
example):

- <Badge type="warning" text="P2" /> **A feature found by its attributes and framed** ([#176](https://github.com/IGNF/isard/issues/176)): an object listed
  by an application (a simulation's buildings, a table of pipes) brought into view by its attributes, even hidden
  underground: its position and box queried (OGC API - Features, WFS), the camera framing the box
  (`map.camera.fit`), the 3D Tiles over it loaded to their finest level, the feature found by its ID and highlighted.
- <Badge type="warning" text="P2" /> **Measured against iTowns on 3D data** ([#178](https://github.com/IGNF/isard/issues/178)): the benchmark's scenes
  with iTowns side by side on the same camera paths (a photomesh, Bâtiments 3D colored by an attribute, the LiDAR HD
  over the relief, the relief under the orthophotos): first render, view complete, frame times, long tasks, memory,
  bytes downloaded, in the Performance guide.

- <Badge type="warning" text="P2" /> **Rasters draped within an area** ([#190](https://github.com/IGNF/isard/issues/190)): a raster layer shown inside (or outside) polygons only, a nautical chart at sea
  and the orthophoto on land, the cut following the coast at any zoom (today an application can do it with
  `addGround` or a tile `loader`).
- <Badge type="warning" text="P2" /> **A performance report** ([#191](https://github.com/IGNF/isard/issues/191)): where a slow map spends its time, for its users and its developers: each layer's GPU time
  (timer queries), the main thread's long tasks, the tiles waiting for their server and for how long, the 3D Tiles'
  levels of detail (tiles drawn, screen-space error, a dataset without coarse levels), the instances drawn; read by an
  application (`map.report()`) and shown by an example panel, with what to do about each cause.
- <Badge type="tip" text="P3" /> **Several elevation sources** ([#179](https://github.com/IGNF/isard/issues/179)): sources composed (a fine terrain over an
  area, a bathymetry under the land), an elevation masked within a polygon (an excavation), elevations added or
  subtracted (a project's earthworks), composed before the ground is drawn, every layer standing on the result.
- <Badge type="tip" text="P3" /> **A time for layers** ([#180](https://github.com/IGNF/isard/issues/180)): a map clock and its control, the layers
  following it (WMTS and WMS `TIME`, features by a time property, 3D Tiles' features by their dates), then tilesets
  changing in time (3D+T).
- <Badge type="tip" text="P3" /> **Objects moving along paths** ([#181](https://github.com/IGNF/isard/issues/181)): glTF animations (skins, morph targets) played, and a model carried along a line at a
  speed, turned along it (a vehicle, a drone, a person), a frame interpolated in the engine rather than instances set
  again at every frame.
- <Badge type="tip" text="P3" /> **Photos projected onto the meshes** ([#187](https://github.com/IGNF/isard/issues/187)): oblique, terrestrial or
  historical photos projected through their camera onto the 3D Tiles, models and terrain, hidden where their camera
  does not see, the best one a pixel among several; their cameras read from STAC (`perspective-imagery`).
- <Badge type="tip" text="P3" /> **Composable effects over the frame** ([#182](https://github.com/IGNF/isard/issues/182)): an application's pass over
  the frame in WGSL (an outline of the selection, an ambient occlusion), reading its color, depth and feature IDs;
  Eye-Dome Lighting, the viewshed's tint and the swipe moved onto it, ordered.
- <Badge type="tip" text="P3" /> **Video in the scene** ([#192](https://github.com/IGNF/isard/issues/192)): a video as a texture on a quad hidden by the scene, or projected onto the meshes from a
  camera's position and orientation, as the panoramas are (a street camera on the buildings it sees).

## Data where it is served <Badge type="warning" text="P2" />

**Today.** isard reads WFS (paged), WMTS, WMS, XYZ and PMTiles, 3D Tiles, COPC point clouds (the LiDAR HD's), GeoJSON,
GPX, KML, TopoJSON, glTF, IFC and COLLADA.

**Next**, in this order:

- <Badge type="warning" text="P2" /> **OGC API - Features and OGC API - Tiles** ([#177](https://github.com/IGNF/isard/issues/177)): features by box and
  by attribute (Part 1, Part 2 for their CRS, Part 3 CQL2 filters), paged by their links, as a source of the lines,
  circles, fills and extrusions; raster and vector tiles from a tileset's metadata and its Tile Matrix Set.
- <Badge type="warning" text="P2" /> **Virtual point clouds** ([#183](https://github.com/IGNF/isard/issues/183)): a survey's many COPC files as one layer
  (a VPC, a STAC ItemCollection of their boxes and counts), only the files in view opened, one point budget and one
  traversal for all.
- <Badge type="warning" text="P2" /> **Cloud-Optimized GeoTIFF** ([#184](https://github.com/IGNF/isard/issues/184)): rasters and elevations read by range
  requests without a tile server, their overviews chosen by the view, decoded and reprojected in the workers, a ramp
  for one band.

**Standards.** [OGC API - Features](https://ogcapi.ogc.org/features/), [OGC API - Tiles](https://ogcapi.ogc.org/tiles/),
[COPC](https://copc.io) and the [VPC](https://github.com/PDAL/wrench/blob/main/vpc-spec.md),
[Cloud-Optimized GeoTIFF](https://www.cogeo.org).

## The whole MapLibre style drawn as vectors <Badge type="info" text="P4" />

**Today.** `vectorTiles().vectors()` draws the fills, lines and circles of the tiles as geometry on the globe and the relief
(see [Basemaps and relief](./basemaps)): sharp at any zoom and pitch, restyled at run time, picked by feature. The
workers cut the tiles and make them ready for the GPU (the tessellation module), the main thread only uploads them;
over the relief, each tile's fills reach no higher nor lower than the ground under it, which keeps them at the frame
rate of the raster path. The style's `fill-extrusion` layers rise into buildings in the same tiles; the fills' outlines,
the lines' caps, joins (`miter`, `bevel`, `round`) and offset (`line-offset`), the colors and opacities following the
camera's zoom, the filters reading it (at the whole zoom under the camera's), the patterns, the lines' blur and
the translations match MapLibre's drawing. Past the
source's deepest level, its tiles are cut again into deeper ones down to level 18 (overzoom), their styles those of
their level, no wall rising where a building is cut at a tile's edge. The rest of the style is still drawn into images
by `raster()`.

**Next.** The rest of MapLibre's style in the geometry, as Mapbox GL and MapLibre draw it on their globe:

- the fills' patterns over the relief on the globe (their average color there today);
- the translations along the ground in a tilted view (on the screen today).

The raster path stays, as a fallback for heavy styles and small devices.

**Standards.** The [Mapbox Vector Tile specification](https://github.com/mapbox/vector-tile-spec), the
[MapLibre style specification](https://maplibre.org/maplibre-style-spec/),
[OGC API - Tiles](https://ogcapi.ogc.org/tiles/).

## A 3D vector map to walk through <Badge type="info" text="P4" />

**Today.** The vector tiles' fills and lines stay vectors on the globe and the relief (`vectors()`), their buildings
rise to their height (in `vectors()` from the style's `fill-extrusion` layers, or on a layer of their own with
`extrusions()`) under their roofs (hipped, gabled, pyramidal or mansard, from OpenStreetMap's `roof:shape` when the
data has it, else generated from their outline) and their windows on their walls (`facades`), and their woods and grass grow 3D trees, broadleaved or conifers by the forest's type, or stand at the
trees of a source that has them (`trees()`, `addTrees`, see
[Trees](./basemaps#trees)): scattered by the workers, one instanced draw, dense near the view. The sun casts their shadows
(`setSun`, see [Sun and shadows](./basemaps#sun-and-shadows)), its light golden as it sinks and the shadows blue
and softer far away; after it sets, the night tints the scene and lights the
windows and the streets. Street lamps line the streets, lit at night (`lamps()`), and the street furniture stands where
the points of interest say (`furniture()`: bus shelters, waste baskets, post boxes, drinking fountains, bicycle racks,
benches along the pedestrian streets and the parks' paths).

**Next.** As Mapbox GL's Standard style shows it, one vector map to walk through at street level, everything drawn as
geometry from the tiles:

- more kinds of trees (palms, poplars, shrubs);
- landmarks as models of their own (today recognized and floodlit at night);

**Standards.** The [MapLibre style specification](https://maplibre.org/maplibre-style-spec/) (its `fill-extrusion`
and model layers), glTF 2.0 and `EXT_mesh_gpu_instancing`.

## Panoramax's street-level photos <Badge type="info" text="P4" />

**Today.** `addPanoramas` projects a vehicle's oriented images onto the scene around the panorama shown (the map's
buildings, 3D Tiles, the relief, a backdrop sphere beyond), and `enter` walks from one panorama to the next at street
level (see [Panoramas and the street-level view](./streetview)); its images come from calibrated cameras
(Stereopolis' format, as iTowns reads them). Panoramax's sequences and photos are drawn from its own style
(`vectorTiles({ style: panoramaxStyle() })`), a photo read from its STAC API (`panoramaxPicture`) stands where it was
taken, facing its way (`addPhoto`: flat on a frame across its field of view, a 360° one on a band round its camera),
and the eye in its place compares it with the 3D map (`setFirstPerson`, `setSwipe`; the [Panoramax](../examples/panoramax)
example); its 360° photos are panoramas (`addPanoramas({ photos })`, `panoramaxSequence`): projected onto the city
around, walked along their sequence.

**Next.** [Panoramax](https://panoramax.ign.fr), the IGN's and OpenStreetMap France's open street-level imagery, on the
map and at street level:

- its photos filtered by date or kind (360° or flat);
- the walk going from a sequence to the ones that cross it, its flat photos in it too;

**Standards.** [STAC](https://stacspec.org) (Panoramax's API), the
[Mapbox Vector Tile specification](https://github.com/mapbox/vector-tile-spec), XMP's GPano (the 360° photos).

## Fluids on the globe <Badge type="info" text="P4" />

**Today.** `addFlow` draws particles carried by a field of velocities (a wind, a current: its east and north
components on a grid of longitudes and latitudes), their trails animated on the globe and the relief and colored by
speed, born in the view and as dense on screen at any zoom (see [Flows](../layers/flows) and the [Wind](../examples/wind)
example, NOAA's GFS over the world through a day). A model's hours are mixed at a time (`fields`, `setTime`), a clock
running through them. The model's files are read in the workers (`map.readGrids`): GRIB2 on a latitude/longitude grid
(simple, complex, spatially differenced and CCSDS packing: NOAA's GFS, Météo-France's AROME, ECMWF's open data) and
classic NetCDF with the CF conventions. In a city, the wind blows through
the streets round the buildings of the vector tiles (`vectorTiles().streetWind`: a potential flow, computed in a worker,
its particles at street level).

**Next.** Wakes and eddies in the streets, and more of the models' files:

- GRIB2 packed in JPEG 2000 (some national services' models) and other grids (Lambert conformal, rotated
  latitude/longitude: ECMWF's and DWD's models on their native grids), NetCDF-4 (HDF5), Zarr; the fields at heights;
- in a city, the wakes and eddies behind the buildings (a simulation of the wind through the streets, a 3D grid read
  from its files), the flow above the roofs, the particles at several heights;
- the same layer for other flows: ocean and river currents, the water of a flood (with the flood maps), smoke or a
  pollutant drifting downwind;

**Standards.** GRIB2 and NetCDF (CF conventions) for the fields of weather and ocean models (Météo-France's AROME,
ECMWF), [OGC API - Environmental Data Retrieval](https://ogcapi.ogc.org/edr/), Zarr for the large grids.

## Several projections on the globe <Badge type="info" text="P4" />

**Today.** The map is Web Mercator, or the globe built on Web Mercator tiles. Data in another projection (Lambert-93
WMTS, GeoJSON in EPSG:2154) is reprojected into it by the workers or the layer (see [Projections](./projections)),
and the poles beyond 85° are out of reach.

**Next.**

- Tile grids other than Web Mercator taken as they are on the globe: EPSG:4326, Lambert-93, the polar grids, the poles
  included, each tile placed by its own grid rather than reprojected into Web Mercator first.
- Flat views in another projection than Web Mercator (Lambert-93 for France, a polar stereographic view).

**Standards.** [OGC Two Dimensional Tile Matrix Set](https://docs.ogc.org/is/17-083r4/17-083r4.html) (17-083r4),
[OGC API - Tiles](https://ogcapi.ogc.org/tiles/), WMTS 1.0.

## Smaller items <Badge type="info" text="P4" />

- Flood maps from a flood model's levels by river section (the example [Rising water](../examples/flood) has one flat
  level).
- The fills of GeoJSON layers over the relief held to the ground under each part, as the vector tiles' are (their
  shadow volumes still span the body's whole relief).
- BIM models (today IFC by web-ifc: each element picked, highlighted and its properties shown, the storeys meshed one
  at a time, the model placed by its `IfcMapConversion`, see [IFC models](../examples/ifc) and the
  [georeferenced BIM scene](../examples/ifc-scene); COLLADA): IFC5 (`.ifcx`), a storey's elements by class (walls,
  windows) shown or hidden, the models' sections cut by a plane.

## Immersive views and new captures <Badge type="info" text="P4" />

- **Gaussian splats** ([#186](https://github.com/IGNF/isard/issues/186)): splats in glTF (`KHR_gaussian_splatting`, SPZ) inside 3D Tiles and as models,
  sorted by depth on the GPU (a compute shader on WebGPU), blended with the scene.
- **WebXR** ([#185](https://github.com/IGNF/isard/issues/185)): immersive VR (a headset walking in a city model) and AR (a building or a network laid on a
  table or in place), the scene drawn per eye, the controllers' rays picking, teleporting and scaling.

**Standards.** [WebXR](https://www.w3.org/TR/webxr/), glTF's `KHR_gaussian_splatting`.
