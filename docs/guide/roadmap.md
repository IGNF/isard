# Roadmap

What isard may do next. Nothing here is started, unless its **Today** says so.

## Priorities

| | Priority | What | In the engine, or in an application |
|---|---|---|---|
| <Badge type="danger" text="P1" /> | next | [The memory budget measured on a phone](#on-phones-a-memory-budget) ([#248](https://github.com/IGNF/isard/issues/248)) | engine |
| <Badge type="danger" text="P1" /> | next | [Composable effects over the frame](#first-what-digital-twin-applications-need) ([#182](https://github.com/IGNF/isard/issues/182)) | engine |
| <Badge type="danger" text="P1" /> | next | [WebXR](#immersive-views-and-new-captures) ([#185](https://github.com/IGNF/isard/issues/185)) | engine |
| <Badge type="warning" text="P2" /> | then | [On a closed network: every asset self-hosted, an audited build](#defence-and-civil-security) ([#262](https://github.com/IGNF/isard/issues/262)) | engine |
| <Badge type="warning" text="P2" /> | then | [MGRS and UTM, a grid over the map](#defence-and-civil-security) ([#263](https://github.com/IGNF/isard/issues/263)) | engine |
| <Badge type="warning" text="P2" /> | then | [A sensor's coverage volume in 3D](#defence-and-civil-security) ([#264](https://github.com/IGNF/isard/issues/264)) | engine |
| <Badge type="warning" text="P2" /> | then | [Volumes between a floor and a ceiling](#defence-and-civil-security) ([#265](https://github.com/IGNF/isard/issues/265)) | engine |
| <Badge type="warning" text="P2" /> | then | [Military symbols and tactical graphics](#defence-and-civil-security) ([#266](https://github.com/IGNF/isard/issues/266)) | engine |
| <Badge type="warning" text="P2" /> | then | [DTED, GeoPackage, MBTiles and NITF](#defence-and-civil-security) ([#267](https://github.com/IGNF/isard/issues/267)) | engine |
| <Badge type="warning" text="P2" /> | then | [A raster's mask from another raster or from vector tiles](#smaller-items) ([#250](https://github.com/IGNF/isard/issues/250)) | engine |
| <Badge type="warning" text="P2" /> | then | [The fills of GeoJSON layers held to the ground](#smaller-items) ([#251](https://github.com/IGNF/isard/issues/251)) | engine |
| <Badge type="warning" text="P2" /> | then | [Several projections on the globe](#several-projections-on-the-globe) ([#252](https://github.com/IGNF/isard/issues/252)) | engine |
| <Badge type="tip" text="P3" /> | later | [Gaussian splats, further](#immersive-views-and-new-captures) ([#253](https://github.com/IGNF/isard/issues/253)), [custom layers on the WebGL2 fallback](#smaller-items) ([#254](https://github.com/IGNF/isard/issues/254)) | engine |
| <Badge type="tip" text="P3" /> | later | [Flood maps by river section](#smaller-items) ([#256](https://github.com/IGNF/isard/issues/256)), [BIM, further](#smaller-items) ([#257](https://github.com/IGNF/isard/issues/257)) | engine, an example |
| <Badge type="info" text="P4" /> | when time allows | [A 3D vector map to walk through](#a-3d-vector-map-to-walk-through) ([#258](https://github.com/IGNF/isard/issues/258)), [Panoramax](#panoramax-s-street-level-photos) ([#259](https://github.com/IGNF/isard/issues/259)), [fluids](#fluids-on-the-globe) ([#260](https://github.com/IGNF/isard/issues/260)) | engine |

**P1**: the next work, what digital twin applications ask of the engine. **P2**: once P1 is done. **P3**: later. **P4**:
when the others leave time. A priority changes as needs do; within a priority, the order of the table. Each item is
discussed in its issue.

Why this order: the requirements of digital twin applications first (P1). Of their list for a 3D engine, the picker on
every layer, the rotation around a roof, the raster draped on some objects, the cut volume, the trees scaled by an
attribute, the raster within an area (2.15, #190) and the performance report (2.14, #191) are done, and since then
their work programme's time (2.16, #180), objects along paths (2.16, #181), photos and video thrown onto the meshes
(2.17 and 2.18, #187, #192) and the thematic map checked never to flicker (2.19, #249). A phone holding the map,
composable effects and WebXR remain. Then what defence and civil security ask of a 3D map, anticipated (P2: closed networks, their coordinates,
symbols, terrain analysis and formats), and the engine's own gaps (P2 too: the masks' other sources, the GeoJSON fills'
cost over the relief, grids other than Web Mercator), the rest later (P3) or when time allows (P4).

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

- <Badge type="danger" text="P1" /> **The budget measured on a phone** ([#248](https://github.com/IGNF/isard/issues/248)): the page kept under its limit through long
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
a vector basemap's buildings and glTF models (`drape`: an ortho on the city, a solar potential on the roofs). An object
listed by an application is brought into view and shown in its 3D Tiles: its box framed on the ground or in space
(`map.fitBounds`), the tiles over it loaded to their finest level, in view or not (`refine`), the feature found by its
properties (`find`) and colored, as the [Find a building](../examples/find-building) example does. The relief composes
several sources (`terrain: { sources }`): a fine terrain over an area, within a polygon, added or subtracted (a
project's earthworks, a pit dug), every layer standing on the result ([A relief of several
sources](../examples/relief-sources)). A raster layer shows within polygons only, or outside them (`mask`: a nautical
chart at sea, the orthophotos on land, the cut along the coast on the ground and on what the raster is draped on), its
tiles left out not fetched ([A raster within an area](../examples/raster-mask)). The map has a clock: layers follow
it (WMTS and WMS `TIME`, features by a time property; [Time series](../examples/time-series)), models play their glTF
animations and move along paths at its time ([Models along paths](../examples/model-paths)). Photos and videos are
thrown onto the scene from their camera, hidden where it does not see ([Projected photos](../examples/projected-image),
[Video in the scene](../examples/video)), or a video laid on a quad. 3D Tiles colored by their features' properties
never show a tile uncolored, checked by `bun run feature-colors` ([Bâtiments 3D by an
attribute](../examples/batiments-3d-theme)).

**Next**, by priority (see [Priorities](#priorities)), the engine's part first, then the applications' (each as an
example):

- <Badge type="danger" text="P1" /> **Composable effects over the frame** ([#182](https://github.com/IGNF/isard/issues/182)): the application's passes over
  the frame in WGSL are there (`map.addEffect`: its color and the scene's depth, ordered, on WebGPU and the WebGL2
  fallback; [Effects over the frame](../layers/custom#effects-over-the-frame)); next, the features' ids as an input (an
  outline of the selection), and Eye-Dome Lighting, the viewshed's tint and the swipe moved onto them.

## Defence and civil security <Badge type="warning" text="P2" />

Anticipated: no request yet, but what armed forces, firefighters and crisis cells ask of a 3D map, on networks of
their own. Much of it is shared with the digital twins': tracks moving along their paths and replayed in time (#181,
#180, done), a drone's video thrown onto the meshes from its camera (#192, #187, done; its KLV metadata read, #278),
effects for night or thermal views (#182), WebXR for training (#185).

**Today.** The map reads any CRS through proj4, PMTiles and KML; `setViewshed` shows what observers see on the relief
and the 3D Tiles, the [Elevation profile](../examples/profile) and [Measure](../examples/measure) examples read the
ground, `setClipVolume` cuts the scene; `lineOfSight` and `addLineOfSight` tell whether a point sees another and the
first obstacle ([Lines of sight](../examples/line-of-sight)), and `setViewshed` with an `altitude` a radar's coverage
at that altitude ([A radar's coverage](../examples/coverage)); the engine's assets are self-hosted (`assetsUrl`), not yet every decoder's.

**Next:**

- <Badge type="warning" text="P2" /> **On a closed network** ([#262](https://github.com/IGNF/isard/issues/262)): no request outside the allowed
  origins, the Draco, Basis and web-ifc decoders, fonts and styles bundled with the package, a test with the network
  cut; an SBOM in each release, a strict CSP, no telemetry.
- <Badge type="warning" text="P2" /> **MGRS and UTM** ([#263](https://github.com/IGNF/isard/issues/263)): positions read under the pointer and typed,
  a grid of MGRS squares and graticules over the globe and the relief.
- <Badge type="warning" text="P2" /> **A sensor's coverage volume in 3D** ([#264](https://github.com/IGNF/isard/issues/264)): the volume a
  radar covers, drawn in space and masked by the relief (its footprint at an altitude done).
- <Badge type="warning" text="P2" /> **Volumes between a floor and a ceiling** ([#265](https://github.com/IGNF/isard/issues/265)): airspace,
  corridors and range rings, translucent, hidden by the relief, picked, tracks tested against them.
- <Badge type="warning" text="P2" /> **Military symbols** ([#266](https://github.com/IGNF/isard/issues/266)): APP-6 and MIL-STD-2525 symbols from
  their codes, decluttered as labels are, and tactical graphics of lines and areas.
- <Badge type="warning" text="P2" /> **Formats** ([#267](https://github.com/IGNF/isard/issues/267)): DTED elevations, GeoPackage (DGIWG profile) and
  MBTiles carried as files, NITF with CADRG and CIB.

**Standards.** NATO APP-6, MIL-STD-2525, MGRS, DTED, the DGIWG GeoPackage profile, NITF (STANAG 4545), MISB ST 0601
(STANAG 4609).

## Data where it is served

**Today.** isard reads OGC API - Features (by box and by CQL2 filter, in another CRS, paged) and OGC API - Tiles (map
tilesets in any tile matrix set, vector tilesets in Web Mercator) ([OGC APIs](./ogcapi)), WFS (paged), WMTS, WMS, XYZ and PMTiles, 3D Tiles (their
Gaussian splats too), COPC point clouds (the LiDAR HD's, a survey cut in tiles opened as the camera moves) and virtual
point clouds (`.vpc`: a survey's many COPC files as one layer, only the files in view opened), Cloud-Optimized GeoTIFF
(rasters and elevations by range requests, without a tile server, decoded and reprojected in the workers), GeoJSON,
GPX, KML, TopoJSON, glTF, IFC and COLLADA.

**Standards.** [OGC API - Features](https://ogcapi.ogc.org/features/), [OGC API - Tiles](https://ogcapi.ogc.org/tiles/),
[COPC](https://copc.io) and the [VPC](https://github.com/PDAL/wrench/blob/main/vpc-spec.md),
[Cloud-Optimized GeoTIFF](https://www.cogeo.org).

## The whole MapLibre style drawn as vectors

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

The fills' patterns are read on the ground under each pixel over the relief, on the globe too, and the translations
move the geometry along the ground, as Mapbox GL and MapLibre draw them (#255). The raster path stays, as a fallback
for heavy styles and small devices.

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

**Next** ([#258](https://github.com/IGNF/isard/issues/258)). As Mapbox GL's Standard style shows it, one vector map to walk through at street level, everything drawn as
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

**Next** ([#259](https://github.com/IGNF/isard/issues/259)). [Panoramax](https://panoramax.ign.fr), the IGN's and OpenStreetMap France's open street-level imagery, on the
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

**Next** ([#260](https://github.com/IGNF/isard/issues/260)). Wakes and eddies in the streets, and more of the models' files:

- GRIB2 packed in JPEG 2000 (some national services' models) and other grids (Lambert conformal, rotated
  latitude/longitude: ECMWF's and DWD's models on their native grids), NetCDF-4 (HDF5), Zarr; the fields at heights;
- in a city, the wakes and eddies behind the buildings (a simulation of the wind through the streets, a 3D grid read
  from its files), the flow above the roofs, the particles at several heights;
- the same layer for other flows: ocean and river currents, the water of a flood (with the flood maps), smoke or a
  pollutant drifting downwind;

**Standards.** GRIB2 and NetCDF (CF conventions) for the fields of weather and ocean models (Météo-France's AROME,
ECMWF), [OGC API - Environmental Data Retrieval](https://ogcapi.ogc.org/edr/), Zarr for the large grids.

## Several projections on the globe <Badge type="warning" text="P2" />

**Today.** The map is Web Mercator, or the globe built on Web Mercator tiles. Data in another projection (Lambert-93
WMTS, GeoJSON in EPSG:2154) is reprojected into it by the workers or the layer (see [Projections](./projections)),
past 85° the globe's polar caps show the rasters whose grid reaches the poles (an azimuthal view of each pole, at the
datum). OGC API - Tiles reads map tilesets in any tile matrix set (its definition read from the tileset's link),
reprojected the same way.

**Next** ([#252](https://github.com/IGNF/isard/issues/252)).

- Tile grids other than Web Mercator taken as they are on the globe: EPSG:4326, Lambert-93, the polar grids, each tile
  placed by its own grid rather than reprojected into Web Mercator first; the relief over the polar caps.
- Flat views in other projections: Lambert-93 and the CC zones are done ([#316](https://github.com/IGNF/isard/issues/316),
  the 3D layers turned by the meridians' convergence next), a polar stereographic view.

**Standards.** [OGC Two Dimensional Tile Matrix Set](https://docs.ogc.org/is/17-083r4/17-083r4.html) (17-083r4),
[OGC API - Tiles](https://ogcapi.ogc.org/tiles/), WMTS 1.0.

## Smaller items

- <Badge type="warning" text="P2" /> A raster's mask from another raster (its alpha, a range of its values), or from a
  vector tiles layer's polygons (today GeoJSON polygons, [Rasters](../layers/rasters#within-an-area); [#250](https://github.com/IGNF/isard/issues/250)).
- <Badge type="warning" text="P2" /> The fills of GeoJSON layers over the relief held to the ground under each part, as the vector tiles' are (their
  shadow volumes still span the body's whole relief; [#251](https://github.com/IGNF/isard/issues/251)).
- <Badge type="tip" text="P3" /> Custom layers on the WebGL2 fallback (not drawn there today, [Custom layers](../layers/custom);
  [#254](https://github.com/IGNF/isard/issues/254)).
- <Badge type="tip" text="P3" /> Flood maps from a flood model's levels by river section (the example
  [Rising water](../examples/flood) has one flat level; [#256](https://github.com/IGNF/isard/issues/256)).
- <Badge type="tip" text="P3" /> BIM models (today IFC by web-ifc: each element picked, highlighted and its properties shown, the storeys meshed one
  at a time, the model placed by its `IfcMapConversion`, see [IFC models](../examples/ifc) and the
  [georeferenced BIM scene](../examples/ifc-scene); COLLADA): IFC5 (`.ifcx`), a storey's elements by class (walls,
  windows) shown or hidden, the models' sections cut by a plane ([#257](https://github.com/IGNF/isard/issues/257)).

## Immersive views and new captures

- <Badge type="tip" text="P3" /> **Gaussian splats, further** ([#253](https://github.com/IGNF/isard/issues/253)): today splats come in 3D Tiles (`KHR_gaussian_splatting`, SPZ; since 2.12, #186) and
  in a SOG file placed by hand (`addSplats`), a capture of millions cut into 3D Tiles with levels of detail by
  `bun run splats:tiles`; sorted and projected on the GPU on WebGPU. Next: a PLY or a splat glTF read directly, the
  sort across tiles, the colors' spherical harmonics past degree 0, picking.
- <Badge type="danger" text="P1" /> **WebXR** ([#185](https://github.com/IGNF/isard/issues/185)): immersive VR (a headset walking in a city model) and AR (a building or a network laid on a
  table or in place), the scene drawn per eye, the controllers' rays picking, teleporting and scaling.

**Standards.** [WebXR](https://www.w3.org/TR/webxr/), glTF's `KHR_gaussian_splatting`.
