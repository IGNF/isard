# Projections

The map is drawn in Web Mercator, flat or on the globe. Data in another coordinate reference system (CRS) is
reprojected into it as it loads, as MapLibre does: raster tiles of another grid are redrawn into Web Mercator tiles,
GeoJSON in projected coordinates is turned into longitudes and latitudes. The map can also be drawn flat in
Lambert-93 or a CC zone ([A flat view in Lambert-93](#a-flat-view-in-lambert-93)), a UTM zone or a polar
stereographic grid, the data placed in it point by point.

Flat, the map goes on across the antimeridian, and zoomed out wider than the world it shows it again on each side, as
MapLibre does (`renderWorldCopies`): the ground, the tiles, the features and their labels, once on every copy. A
marker stands on its copy nearest to the center; point clouds, 3D Tiles, the network's heat map and custom layers
are drawn on that copy only.

## Built-in CRSs

| CRS | |
|---|---|
| `EPSG:4326` (`CRS:84`, and the geographic ETRS89 `EPSG:4258`, RGF93 `EPSG:4171`) | longitudes and latitudes |
| `EPSG:3857` | Web Mercator in metres |
| `EPSG:2154` | Lambert-93, France's official projection (Lambert Conformal Conic on RGF93/GRS80) |
| `EPSG:3942` to `EPSG:3950` | the nine conic zones CC42 to CC50 of France |
| `EPSG:32601` to `EPSG:32660`, `EPSG:32701` to `EPSG:32760` | the UTM zones of WGS 84, north and south |
| `EPSG:25828` to `EPSG:25838` | the UTM zones of ETRS89 (Europe) |
| `EPSG:5490`, `EPSG:2972`, `EPSG:2975`, `EPSG:4471`, `EPSG:4467` | the French overseas territories' UTM grids (Antilles, French Guiana, Réunion, Mayotte, Saint Pierre and Miquelon) |
| `EPSG:3413`, `EPSG:3995`, `EPSG:3031` | polar stereographic: NSIDC's north, the Arctic's, the Antarctic's |
| `EPSG:32661`, `EPSG:32761` | the Universal Polar Stereographic, north and south |

A name may be written `EPSG:2154`, `urn:ogc:def:crs:EPSG::2154` or `http://www.opengis.net/def/crs/EPSG/0/2154` (as
WFS and GeoJSON files write it). The projections are computed by the package's geodesy module, the engine's own
code (`crates/domain/geodesy`, in WebAssembly, embedded in the package and ready at its import), exactly: within a
micrometre of [PROJ](https://proj.org) on the reference points of the tests (Lambert-93 across France and Corsica,
every CC zone, UTM up to 6° off its central meridian and near the antimeridian, the polar grids), forward and back. WGS 84, ETRS89 and RGF93
are taken as one datum: they differ by less than a metre in Europe. CRSs on the old French datum NTF (Lambert I to IV,
Lambert II étendu) need a datum shift of up to a hundred metres: plug them with proj4 (below).

```ts
import { getCrs, lambertConformalConic, polarStereographic, transverseMercator } from 'isard/projections';

getCrs('EPSG:2154').forward([2.3461, 48.8462]); // [652011.88, 6860882.57]: the Panthéon in Lambert-93
getCrs('EPSG:32631').inverse([452025.15, 5410564.93]); // [2.3461, 48.8462]
```

`lambertConformalConic({ lat0, lon0, lat1, lat2, x0, y0, a, f })` and `transverseMercator({ lon0, k0, x0, y0, a, f
})` make other CRSs of these projections (Belgian Lambert 2008, a Gauss-Krüger zone…; `a` and `f` the ellipsoid's
semi-major axis and flattening, GRS80's by default), and `polarStereographic` another polar grid. Each gives a `Crs`:
`forward`, `inverse`, `forwardMany` and `inverseMany` (an array of points in place, in one call), `gridNorth`.

## Any other CRS: proj4

A proj4 definition on WGS 84's datum, in metres (Lambert Conformal Conic, Transverse Mercator, UTM, polar
stereographic), is read by isard itself and named for every place that takes a CRS:

```ts
import { registerCrs } from 'isard/projections';

registerCrs('EPSG:3812', '+proj=lcc +lat_0=50.797815 +lon_0=4.359215833 +lat_1=49.8333333333333 +lat_2=51.1666666666667 ' +
  '+x_0=649328 +y_0=665262 +ellps=GRS80 +towgs84=0,0,0,0,0,0,0 +units=m +no_defs'); // Belgian Lambert 2008
```

Any other (another datum, another method) is an object with `forward([lon, lat])` and `inverse([x, y])` (an
`ApplicationCrs`): a converter of [proj4](https://github.com/proj4js/proj4js) is one, given as it is or by name. It
stays on the page and converts a point at a time.

```ts
import proj4 from 'proj4';
import { registerCrs } from 'isard/projections';

proj4.defs('EPSG:27572', '+proj=lcc +lat_1=46.8 +lat_0=46.8 +lon_0=0 +k_0=0.99987742 +x_0=600000 +y_0=2200000 ' +
  '+a=6378249.2 +b=6356515 +towgs84=-168,-60,320,0,0,0,0 +pm=paris +units=m +no_defs');
registerCrs('EPSG:27572', proj4('EPSG:27572')); // Lambert II étendu, NTF: now a name like the others
map.addRaster({ url, grid: { crs: proj4('EPSG:27572'), matrices } }); // or the object itself
```

## Rasters in another grid

```ts
map.addRaster({
  url: 'https://…/wmts?…&TILEMATRIXSET=2154_10cm_6_20&TILEMATRIX={z}&TILECOL={x}&TILEROW={y}',
  grid: {
    crs: 'EPSG:2154',
    matrices: [{ id: '0', resolution: 209715.2, origin: [0, 12000000], tileWidth: 256, tileHeight: 256 }, /* … one per level */],
    bounds: [-5.5, 41, 10, 51.5],
  },
});
```

A `grid` is the tile matrix set of a WMTS in any CRS: per level its `resolution` (CRS units per pixel), the `origin`
of its tile (0, 0) (the top-left corner), its tile size in pixels (`tileWidth`, `tileHeight`), optionally its `matrixWidth`, `matrixHeight`
and `limits` (the tiles the service has), and `id`, written for `{z}` in the URL (`{x}` the column, `{y}` the row,
from the north). `bounds` (longitudes and latitudes) keeps the layer from asking for tiles where the source has
nothing. `minZoom` and `maxZoom` are then the map's zooms, by default those the levels span.

Each Web Mercator tile is planned by the engine: a mesh of 17 × 17 points of the tile is projected into the source CRS
(289 projections a tile, whatever its size), the source level of the same pixel size picked, the source tiles under
the tile listed. The source tiles are fetched (with CORS) and decoded off the main thread, the last 96 kept decoded for
the neighbouring tiles, laid side by side, and the GPU draws every pixel of the tile from them, its position
interpolated in the mesh, its color between the four nearest source pixels. The mesh is exact to a hundredth
of a source pixel from zoom 5 (a third of a pixel at zoom 3, where a tile covers France), tiles meet without seams,
and a source tile edge falling on a tile edge fetches nothing more.

### From WMTS capabilities

```ts
import { wmtsGrid } from 'isard/projections';

const grid = await wmtsGrid('https://…/wmts?SERVICE=WMTS&REQUEST=GetCapabilities', 'LAYER', { matrixSet: 'MATRIXSET' });
map.addRaster({ url: 'https://…/wmts?…&LAYER=LAYER&TILEMATRIXSET=MATRIXSET&TILEMATRIX={z}&TILECOL={x}&TILEROW={y}', grid });
```

`wmtsGrid` reads the tile matrix set of a layer (its first one if none is named) from the capabilities: resolutions
from the scale denominators (in degrees for a geographic CRS), corners (EPSG:4326's with the latitude first), the
layer's `TileMatrixLimits` and its `WGS84BoundingBox`, into a `TileMatrixSet`. The capabilities and the set are read
by the services module (`isard-layers::xyz::tile_matrix_set`; `wmtsCapabilities(url)` gives all the layers and sets as
the document says them); `parseWmtsGrid(xml, layer, { matrixSet })` reads a document you have. Both resolve
asynchronously.

### From OGC API - Tiles

`ogcMapTiles(url, { tileMatrixSet })` reads a map tileset in any tile matrix set: its definition (the OGC 2D Tile Matrix
Set in JSON, 17-083r4) from the tileset's `tiling-scheme` link, the tileset's limits in it, as the raster layer's
`grid` (see [OGC APIs](./ogcapi#tiles)). `parseTileMatrixSet(json)` reads the JSON text of a tile matrix set you have
into a `grid`, for tiles of any URL template. `ogcSource(url, { tileMatrixSet })` reads a vector tileset in another tile
matrix set as a style's source, its tiles redrawn as Web Mercator ones by the map's workers (a CRS built into isard).

### A WMS in another CRS

```ts
map.addRaster({
  url: 'https://…/wms?SERVICE=WMS&VERSION=1.3.0&REQUEST=GetMap&CRS=EPSG:2154&BBOX={bbox}&WIDTH={width}&HEIGHT={height}&LAYERS=…&FORMAT=image/png&TRANSPARENT=TRUE',
  grid: { crs: 'EPSG:2154', matrices: [], bounds: [-5.5, 41, 10, 51.5] },
});
```

A grid with no matrix asks for one image a tile: `{bbox}` is the box of the Web Mercator tile in the CRS (minimum
x, minimum y, maximum x, maximum y), a pixel larger, `{width}` and `{height}` the tile's size. A WMS 1.3.0 in a CRS
whose axes put the latitude first (EPSG:4326, EPSG:4258, EPSG:4171) is sent it so, as the standard says.

### Longitudes and latitudes

`grid: 'equirectangular'` is the grid of NASA's Trek and of WorldCRS84Quad (two 256 px tiles side by side at level 0)
as a preset of the above, its `minZoom` and `maxZoom` levels of that grid ([rasters](../layers/rasters#equirectangular-tiles)).

### The poles

Web Mercator's tiles stop at 85.05° of latitude. A raster whose grid reaches past it (longitudes and latitudes, a polar
grid; no `bounds` short of it) fills the globe's polar caps too: once the globe shows, each pole's image is planned as
an azimuthal view of the pole to 85.05° (1024 pixels a side, some 1.1 km a pixel), drawn from the source's level of
that size by the engine, and laid on the sphere over the globe's color, in the layers' order, with their
opacity and saturation. The caps lie at the datum (no relief over them), and fade into the plane with the globe.

## The Géoplateforme in Lambert-93

The Géoplateforme serves some layers in Lambert-93 only, or in Lambert-93 too: PLAN IGN (`GEOGRAPHICALGRIDSYSTEMS.PLANIGNV2.L93`),
the high resolution orthophotos (`HR.ORTHOIMAGERY.ORTHOPHOTOS.L93`), the cadastre (`CADASTRALPARCELS.PARCELLAIRE_EXPRESS.L93`,
`CADASTRALPARCELS.PARCELS.L93`)… in tile matrix sets of 5 and 10 cm named
`2154_10cm_6_20`, `2154_5cm_6_22`… (one pyramid: 209 715.2 m a pixel at level 0, halved at each level, from the corner
(0, 12 000 000)). `geoplateformeWmts` knows them:

```ts
map.addRaster(geoplateformeWmts('GEOGRAPHICALGRIDSYSTEMS.PLANIGNV2.L93', { matrixSet: '2154_10cm_6_20', format: 'image/jpeg' }));
map.addRaster(geoplateformeWmts('CADASTRALPARCELS.PARCELLAIRE_EXPRESS.L93', { matrixSet: '2154_10cm_12_20' }));
map.addRaster(geoplateformeWms('CADASTRALPARCELS.PARCELLAIRE_EXPRESS', { crs: 'EPSG:2154' })); // the WMS in Lambert-93
```

The matrix set of each layer is in the [capabilities](https://data.geopf.fr/wmts?SERVICE=WMTS&REQUEST=GetCapabilities)
(3 MB); another set is read with `wmtsGrid` and given as `grid`. The services answer with CORS, and 404 outside a
layer's limits (left empty). PLAN IGN reprojected from Lambert-93 and the same map in its Web Mercator grid match to
within 0.06 pixel across France (cross-correlation of the two, from Brest to Strasbourg and Bastia).

## GeoJSON in another CRS

```ts
const parcels = await geoplateformeWfs('CADASTRALPARCELS.PARCELLAIRE_EXPRESS:parcelle', box, { srsName: 'EPSG:2154' });
map.addFills({ data: parcels }); // reprojected: the collection names its CRS
map.addLines({ data: reproject(roads, 'EPSG:32631') }); // coordinates in UTM 31N, no crs member
```

The feature layers reproject a collection whose legacy `crs` member names its CRS (GeoJSON of 2008, the output of a
WFS asked for in another `SRSNAME`), once per collection. `reproject(data, crs)` does it for data without one, or in a
CRS of your own; it copies the features with new geometries (properties shared, altitudes kept). The features a layer
hands back (`pickFeature`, `hoverfeature`) are the reprojected ones, in longitudes and latitudes.

## A flat view in Lambert-93

`projection: 'EPSG:2154'` (in `GeoMap.create`'s options, or `map.setProjection('EPSG:2154')`) draws the map flat in
Lambert-93, as iTowns' `PlanarView`: France in its true shape and scale (Web Mercator's grows by some 45 % from the
Pyrenees to the north), the grid's north up, the kilometric grid square. The conic conformal zones are there too
(`'EPSG:3942'` to `'EPSG:3950'`).

```ts
const map = await GeoMap.create(element, { center: [2.35, 48.85], zoom: 12, projection: 'EPSG:2154' });
map.setProjection('mercator'); // and back
```

The data stays as it is: the tiles, the features, the relief keep their Web Mercator form, and every point is placed
on the plane of the projection as it is drawn (on the GPU, from its offset to the view's center: as precise as Web
Mercator's plane at street level). A zoom level has the metres per pixel of Web Mercator's at the projection's
latitude of origin (46.5° for Lambert-93), wherever the view goes. The picking, the coordinates under the pointer and
the camera's moves work on that plane; `map.projected(point)` gives the easting and northing under a screen point (in
the map's conic projection, or the CRS asked for). glTF models, 3D Tiles, point clouds and the page's custom layers
stand on it turned by the meridians' convergence where they are, at its scale. The bearing counts from the grid's north:
at bearing 0 the CRS's northing goes up the screen, as on a paper map in that projection.

Its limits: a raster served in Lambert-93 is reprojected into Web Mercator's tiles, then placed on the plane
(resampled twice, a little softer than in its own grid); the view goes no farther out than zoom 3, nor than some 115°
of longitude from the projection's central meridian, where the cone would wrap round onto itself.

## A flat view in a UTM zone

The same in a transverse Mercator projection: the UTM zones of WGS 84 (`'EPSG:32601'` to `'EPSG:32660'` north,
`'EPSG:32701'` to `'EPSG:32760'` south) and of ETRS89 (`'EPSG:25828'` to `'EPSG:25838'`), and the French overseas
territories' grids, each a UTM zone on GRS 80, as the IGN maps them:

| Territory | Projection | |
|---|---|---|
| Guadeloupe, Martinique, the northern Antilles | RGAF09 UTM 20 N | `'EPSG:5490'` |
| French Guiana | RGFG95 UTM 22 N | `'EPSG:2972'` |
| Réunion | RGR92 UTM 40 S | `'EPSG:2975'` |
| Mayotte | RGM04 UTM 38 S | `'EPSG:4471'` |
| Saint Pierre and Miquelon | RGSPM06 UTM 21 N | `'EPSG:4467'` |

```ts
const map = await GeoMap.create(element, { center: [-61.66, 16.04], zoom: 12, projection: 'EPSG:5490' });
map.addCrsGrid({ crs: 'EPSG:5490' }); // its kilometres, square
```

The projection is conformal: a function of one complex variable, the isometric latitude and the longitude. Around the
view's center the GPU sums its power series in a point's offset to the center (its first five terms, worked out in
double precision as the view moves: within a tenth of a pixel over a territory), and the projection itself, exact to
the millimetre (Krüger's series), places the camera and turns the plane back into longitudes and latitudes. A zoom
level has the metres per pixel of Web Mercator's at the equator, the zones' latitude of origin (at Réunion's
latitude, a map some 7 % smaller than Web Mercator's at the same zoom, a tenth of a level). The view goes no farther out than zoom 5, nor than some 28° of longitude
from the zone's central meridian. [Example](../examples/overseas).

## A polar view

```ts
const map = await GeoMap.create(element, { center: [-40, 74], zoom: 2.6, projection: 'EPSG:3413' });
map.addCrsGrid({ crs: 'EPSG:3413' }); // its kilometres
```

The same in a polar stereographic projection: NSIDC's north (`'EPSG:3413'`), the Arctic's (`'EPSG:3995'`), the
Antarctic's (`'EPSG:3031'`), the Universal Polar Stereographic's (`'EPSG:32661'`, `'EPSG:32761'`). The polar
stereographic is the conformal conic's limit at a pole (its cone flattened onto the pole's tangent plane), so the GPU
places each point as it does in Lambert-93. A zoom level has the metres per pixel of Web Mercator's at the grid's
standard parallel (70° N for EPSG:3413). The data stays Web Mercator's: it reaches 85.05° of latitude, and the pole
beyond is left blank. [Example](../examples/polar).

On a projected plane, a tile's edges are curved (a polar grid's parallels are circles): its tiles are drawn as a grid of
16 × 16 cells, as on the globe, where Web Mercator's plane draws two triangles.

## Prepared before the map

Data you control can be reprojected once instead, by the command line on the engine's own projections
(`isard reproject parcels-l93.geojson parcels.geojson`, a GeoTIFF as well): the map then loads longitudes and
latitudes. [Data prepared before the map](./prepare) says when to prepare and when to reproject on the fly.

## Limits

- Views in Web Mercator, on the globe, or flat in Lambert-93, the CC zones, the UTM zones (the overseas territories'
  grids among them) and the polar stereographic grids; no other projection. A polar view stops at 85.05°: the pole is
  blank.
- The polar caps have no relief, and 1024 pixels a pole: the globe's view of them, not a map of the poles to zoom
  into (the flat view stops at 85.05°).
- Datum shifts are not applied: the built-in CRSs share WGS 84's datum (within a metre); a CRS on another datum
  (NTF…) needs proj4 with its `+towgs84` or grid.
- Rasters are resampled once, into the map's tiles: a source drawn at its own pixel size, not sharper. Their colors are
  interpolated (bilinear), right for maps and imagery, not for classes or values to read back.
- A CRS projects through the page's geodesy module (the plan of each tile, built-in or custom); the drawing is the
  GPU's either way.

The [Lambert-93 example](../examples/lambert93) shows PLAN IGN reprojected from Lambert-93 over the Web Mercator
basemap, the arrondissements of Paris from a WFS in EPSG:2154 and a GPX file.
