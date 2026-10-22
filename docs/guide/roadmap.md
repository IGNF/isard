# Roadmap

What isard may do next. Nothing here is started; the order is not a commitment.

## Vector tiles drawn as vectors on the globe

**Today.** Vector tiles (PLAN IGN, OpenMapTiles) are rasterized by the basemap workers into image tiles, draped over
the ground as an orthophoto is (see [Basemaps and relief](./basemaps)); iTowns shows vectors on its globe the same
way. Only the labels (a symbol layer kept on top) and the buildings (`vectorTiles().extrusions()`) are drawn in 3D.

**Next.** Lines, fills and extrusions of the tiles tessellated and drawn as geometry, as Mapbox GL and MapLibre do on
their globe: sharp at any zoom and any pitch, styled at run time without drawing the tiles again, picked by feature.

- The workers already cut the polygons of a tile (the `polygons` job of the extrusions), and the engine has line,
  fill and extrusion layers: what is missing is geometry that follows the curve of the globe and the relief, tile
  by tile, and the whole MapLibre style in it (zoom expressions, dashes, patterns, the order of the layers).
- The raster path stays, as a fallback for heavy styles and small devices.

**Standards.** The [Mapbox Vector Tile specification](https://github.com/mapbox/vector-tile-spec), the
[MapLibre style specification](https://maplibre.org/maplibre-style-spec/),
[OGC API - Tiles](https://ogcapi.ogc.org/tiles/).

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

- Flood maps over the relief (water depth as a ground shader) as a full example.
- Text along curved lines, and repeated along long ones.
- Labels fading in and out instead of popping.
