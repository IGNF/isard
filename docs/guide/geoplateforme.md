# Géoplateforme (IGN) data

The [Géoplateforme](https://geoservices.ign.fr/) serves the IGN's data of France openly, without a key: maps,
orthophotos, relief, buildings, roads, administrative units. Isard takes all of it in one option or one call, and
credits the IGN by itself wherever its rasters are shown (`IGN_ATTRIBUTION`). The helpers of this page are also
gathered in their own entry point: `import { geoplateformeWfs, geoplateformeWmts } from 'isard/geoplateforme'`.

## In a word

```ts
import { batiments3d, bdtopoBuildings, GeoMap } from 'isard';

const map = await GeoMap.create(container, { preset: 'ign-3d', center: [2.3431, 48.8858], zoom: 16 });
map.addExtrusions(await bdtopoBuildings([2.332, 48.877, 2.356, 48.893])); // the BD TOPO buildings of a box
map.addTiles3d(batiments3d()); // the Bâtiments 3D, in altitudes: raised by the geoid, colored, picked
```

| Preset | |
|---|---|
| `'ign'` | PLAN IGN (vector, grey) |
| `'ign-3d'` | PLAN IGN over the IGN relief, pitched: for buildings, meshes, viewsheds |
| `'ign-ortho-3d'` | the orthophotos over the IGN relief, pitched |

The options given win over the preset's (`IGN_PRESETS` to spread or read them). `bdtopoBuildings(box, { defaultHeight,
color })` gives the options of an extrusion layer, from the WFS: each building up to its ridge under a roof from its
eaves to its ridge where the BD TOPO gives their altitudes (most of the towns; not Paris yet), else at its `hauteur`
(its eaves) under a roof generated within (`bdtopoRoofs()`: the same for data of your own);
`batiments3d(options)` those of the IGN's Bâtiments 3D (`geoid: true`: their heights are altitudes). They are a beta:
their server answers the pages of a few origins only (the IGN's sites, isard's documentation, see the example
[Bâtiments 3D](../examples/batiments-3d)); a page of another origin loads them through a proxy
(`batiments3d({ url })`).

## Basemaps

```ts
GeoMap.create(container, { basemap: 'ign-plan-grey-vector' });
```

| Basemap | What it is |
|---|---|
| `'ign-plan-grey-vector'`, `'ign-plan-vector'` | PLAN.IGN vector tiles with their MapLibre styles (grey, standard), labels above your layers |
| `'ign-plan-grey'`, `'ign-plan'` | PLAN.IGN raster tiles (WMTS), grey or in colour |
| `'ign-ortho'` | the orthophotos (20 cm in France, worldwide imagery at low zoom) |

The names before 0.2 (`'plan'`, `'plan-grey'`, `'ortho'`, `'plan-vector'`, `'plan-grey-vector'`) throw an error
naming the new one. The PLAN.IGN styles are also `PLAN_STYLES.grey` and `PLAN_STYLES.standard`, for `vectorTiles()`:

```ts
const tiles = map.vectorTiles({ style: PLAN_STYLES.standard });
tiles.vectors({ layers: (l) => l['source-layer'] === 'hydro_reseau' }); // its rivers alone, on their own layer
```

## Hillshade and relief

```ts
GeoMap.create(container, { basemap: 'ign-plan', hillshade: 0.4, terrain: 'ign' });
map.setTerrain({ model: 'ign', exaggeration: 1.5 });
```

`hillshade` lays the IGN's shading over the basemap. `terrain: 'ign'` lifts the ground by the RGE ALTI (1 to 5 m,
from the Géoplateforme's WMS as raw floats), its NGF-IGN69 altitudes raised by the French geoid height so that 3D Tiles
(ellipsoidal heights, such as the IGN's photomeshes) sit on it; `geoid: false` keeps them as served.

## Any WMTS or WMS layer

```ts
map.addRaster(geoplateformeWmts('ORTHOIMAGERY.ORTHOPHOTOS.IRC', { format: 'image/jpeg' })); // infrared
map.addRaster(geoplateformeWms('CADASTRALPARCELS.PARCELLAIRE_EXPRESS', { opacity: 0.8 }));   // the cadastre
```

`geoplateformeWmts` takes a layer of the
[WMTS capabilities](https://data.geopf.fr/wmts?SERVICE=WMTS&REQUEST=GetCapabilities) (its Web Mercator grid, `PM`),
`geoplateformeWms` layers of the [WMS](https://data.geopf.fr/wms-r/wms?SERVICE=WMS&REQUEST=GetCapabilities), asked
for tile by tile in EPSG:3857. Both return the options of `addRaster` (opacity, zoom range, saturation…), the IGN's
credits included.

The layers served in Lambert-93 (PLAN IGN, the high resolution orthophotos, the cadastre…) are reprojected by the map:

```ts
map.addRaster(geoplateformeWmts('GEOGRAPHICALGRIDSYSTEMS.PLANIGNV2.L93', { matrixSet: '2154_10cm_6_20', format: 'image/jpeg' }));
map.addRaster(geoplateformeWms('CADASTRALPARCELS.PARCELLAIRE_EXPRESS', { crs: 'EPSG:2154' }));
```

See [Projections](./projections#the-geoplateforme-in-lambert-93).

## Features: BD TOPO, ADMIN EXPRESS…

```ts
const buildings = await geoplateformeWfs<BdTopoBuilding>('BDTOPO_V3:batiment', [2.414, 48.84, 2.432, 48.851]);
map.addExtrusions({ data: buildings, ...bdtopoRoofs() }); // their eaves, their ridge and their roof between
```

`geoplateformeWfs` fetches the features of a WFS type in a box (west, south, east, north) as GeoJSON in longitudes and
latitudes, up to `count` (5000 by default): buildings, roads (`BDTOPO_V3:troncon_de_route`), communes
(`ADMINEXPRESS-COG.LATEST:commune`)… The features are your layers' data: credit them with the map's
`attributionControl: { customAttribution: IGN_ATTRIBUTION }` when no IGN basemap shows. With `srsName: 'EPSG:2154'`
they come in Lambert-93 (the box stays in degrees), the collection naming its CRS: the layers reproject it.

## Geocoding, routes and altitudes

```ts
const places = await geoplateformeGeocode('place de la cathédrale strasbourg');
map.flyTo({ center: places[0].lonLat, zoom: 17 });

const here = await geoplateformeReverseGeocode([2.3522, 48.8566]);
const route = await geoplateformeRoute([2.3522, 48.8566], [2.2945, 48.8584], { profile: 'pedestrian' });
const area = await geoplateformeIsochrone([2.3522, 48.8566], 600);
const heights = await geoplateformeElevations([6.8652, 45.8326, 2.3522, 48.8566]);
```

The Géoplateforme's services, open and without a key, one question and one answer each:

- `geoplateformeGeocode(text, { count, signal })`: the places of France matching a text as it is typed (its completion
  service, addresses and place names): their label, position and kind (`'address'` or `'place'`). The
  `SearchControl` uses it by default.
- `geoplateformeReverseGeocode(lonLat, { count, signal })`: the addresses and points of interest at a position, the
  nearest first.
- `geoplateformeRoute(start, end, { profile, optimization, signal })`: a route on the BD TOPO, by car or on foot, the
  fastest or the shortest: its line (`path`), length (metres), time (seconds) and box; undefined where no road joins
  the places.
- `geoplateformeIsochrone(point, value, { profile, cost, direction, signal })`: the area reached within `value`
  seconds (or metres, `cost: 'distance'`), as polygons.
- `geoplateformeElevations(lonLat, { signal })`: the ground's altitude at points (longitudes and latitudes
  interleaved), from the RGE ALTI, without loading any tile; NaN where there is none.

They run in the services module (`isard-services`, loaded the first time one is asked), through the page's request
rules (`setRequestHeaders`, `setAllowedOrigins`). A WMTS's or an OGC API's catalog: `wmtsCapabilities(url)`,
`ogcCollections(url)`.

## LiDAR HD

```ts
const tiles = await geoplateformeWfs<{ url_npl: string }>('IGNF_LIDAR-HD_METADONNEE:metadata', [2.349, 48.852, 2.351, 48.854]);
map.addPointCloud({ url: tiles.features[0].properties.url_npl, colorBy: 'classification', edl: true });
```

The IGN's LiDAR HD covers France with about ten points per square metre, classified (ground, vegetation, buildings,
water, bridges…), in tiles of 1 km² distributed as [COPC](../layers/pointclouds): `addPointCloud` reads a tile by
range requests, the nodes in view only, its Lambert-93 and NGF-IGN69 altitudes placed on the relief (`terrain: 'ign'`)
by the French geoid. The URL of each tile is the `url_npl` of the WFS type `IGNF_LIDAR-HD_METADONNEE:metadata` (its
footprint the feature's geometry). The Géoplateforme allows 10 requests a second: the layer asks 8 at most
(`requestsPerSecond`). Licence Ouverte (Etalab 2.0): credit the IGN.

The whole of France in one layer: `map.addPointCloud(lidarHd())` opens the tiles around the center as the camera
moves (from zoom 14), traversed as one; see [a survey cut in tiles](../layers/pointclouds#a-survey-cut-in-tiles).
Higher up, the surface model of LiDAR HD shaded stands in for the points:
`geoplateformeWmts('IGNF_LIDAR-HD_MNS_ELEVATION.ELEVATIONGRIDCOVERAGE.SHADOW', { matrixSet: 'PM_0_18' })`.

## Private sources

A private stream of the Géoplateforme (`https://data.geopf.fr/private/…`: its WMTS, WMS, WFS, TMS) wants an account
or a token on every request, in an `Authorization` header: a page of another origin may send this header (CORS), not
`apikey`. An account goes as Basic (its login and password), a token of the Géoplateforme's single sign-on, or of
another server's, as Bearer:

```ts
import { setRequestHeaders } from 'isard';

setRequestHeaders('https://data.geopf.fr/private/', { Authorization: `Basic ${btoa(`${login}:${password}`)}` });
setRequestHeaders('https://data.geopf.fr/private/', { Authorization: `Bearer ${token}` });
```

Every request isard makes to a URL starting with the prefix gets the headers: from the page (styles, sprites,
glyphs, WFS, capabilities), its workers (vector tiles, 3D Tiles, point clouds) and its engine (raster tiles, relief,
tilesets). For the whole page, the maps to come too; called again with a renewed token, without headers to stop. The
server must allow these headers (CORS). See the example [Private sources](../examples/private-sources).

## Examples

The [network](../examples/network), [buildings](../examples/buildings), [GeoJSON](../examples/geojson),
[relief](../examples/relief), [globe](../examples/globe), [3D Tiles](../examples/tiles3d) and
[Lambert-93](../examples/lambert93) and [point cloud](../examples/pointcloud) examples are built on the Géoplateforme's
data.
