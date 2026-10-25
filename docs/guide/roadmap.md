# Roadmap

What isard may do next. Nothing here is started, unless its **Today** says so; the order is not a commitment.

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

**Next.** The rest of MapLibre's style in the geometry, as Mapbox GL and MapLibre draw it on their globe:

- the fills' patterns over the relief on the globe (their average color there today);
- the translations along the ground in a tilted view (on the screen today).

The raster path stays, as a fallback for heavy styles and small devices.

**Standards.** The [Mapbox Vector Tile specification](https://github.com/mapbox/vector-tile-spec), the
[MapLibre style specification](https://maplibre.org/maplibre-style-spec/),
[OGC API - Tiles](https://ogcapi.ogc.org/tiles/).

## A 3D vector map to walk through

**Today.** The vector tiles' fills and lines stay vectors on the globe and the relief (`vectors()`), their buildings
rise to their height (in `vectors()` from the style's `fill-extrusion` layers, or on a layer of their own with
`extrusions()`) under their roofs (in `vectors()`: hipped, gabled, pyramidal or mansard, from OpenStreetMap's
`roof:shape` when the tiles have it, else generated from their outline), and their woods and grass grow 3D trees (`trees()`, see
[Trees](./basemaps#trees)): scattered by the workers, one instanced draw, dense near the view. The sun casts their shadows
(`setSun`, see [Sun and shadows](./basemaps#sun-and-shadows)); after it sets, the night tints the scene and lights the
windows and the streets.

**Next.** As Mapbox GL's Standard style shows it, one vector map to walk through at street level, everything drawn as
geometry from the tiles:

- trees of several kinds (broadleaved, conifers, by the forest's type), placed at the trees of a source that has
  them (the trees of a city's open data), simplified far away instead of thinned;
- the buildings' facades, and roofs over the concave outlines (flat today) and on `extrusions()`;
- landmarks and street furniture as models at their positions;
- light: the sun's color through the day (golden at dusk), softer shadows far away;

**Standards.** The [MapLibre style specification](https://maplibre.org/maplibre-style-spec/) (its `fill-extrusion`
and model layers), glTF 2.0 and `EXT_mesh_gpu_instancing`.

## Fluids on the globe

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

## Several projections on the globe

**Today.** The map is Web Mercator, or the globe built on Web Mercator tiles. Data in another projection (Lambert-93
WMTS, GeoJSON in EPSG:2154) is reprojected into it by the workers or the layer (see [Projections](./projections)),
and the poles beyond 85° are out of reach.

**Next.**

- Tile grids other than Web Mercator taken as they are on the globe: EPSG:4326, Lambert-93, the polar grids, the poles
  included, each tile placed by its own grid rather than reprojected into Web Mercator first.
- Flat views in another projection than Web Mercator (Lambert-93 for France, a polar stereographic view).

**Standards.** [OGC Two Dimensional Tile Matrix Set](https://docs.ogc.org/is/17-083r4/17-083r4.html) (17-083r4),
[OGC API - Tiles](https://ogcapi.ogc.org/tiles/), WMTS 1.0.

## Smaller items

- Flood maps from a flood model's levels by river section (the example [Rising water](../examples/flood) has one flat
  level).
- The fills of GeoJSON layers over the relief held to the ground under each part, as the vector tiles' are (their
  shadow volumes still span the body's whole relief).
