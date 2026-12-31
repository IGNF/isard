# Working in Lambert-93

isard draws on the globe and in Web Mercator, and takes Lambert-93 (EPSG:2154) everywhere else: the data in it are
reprojected, and the map shows, measures and takes coordinates in it, with the same layers and the same precision (f64
relative to the camera, centimetres at any zoom). The map itself can also be drawn flat in Lambert-93
([below](#a-flat-view-in-lambert-93)).

## The data

| Data in Lambert-93 | In isard |
|---|---|
| A WMTS in its Lambert-93 matrix set (the Géoplateforme's `2154_10cm_6_20`, `2154_5cm_6_22`…) | `geoplateformeWmts(layer, { matrixSet: '2154_10cm_6_20' })`, or `grid: await wmtsGrid(…)` for another server: reprojected by the engine |
| A WMS in EPSG:2154 | `geoplateformeWms(layers, { crs: 'EPSG:2154' })` |
| A WFS in EPSG:2154 | `geoplateformeWfs(type, box, { srsName: 'EPSG:2154' })`, `map.followWfs(layer, { srsName: 'EPSG:2154' })`: the collection names its CRS, the layers reproject it |
| GeoJSON in Lambert-93 | its `crs` member, or `reproject(data, 'EPSG:2154')` |
| A Shapefile, a CSV | `data: { url: 'communes.zip', format: 'shapefile' }` (its `.prj`), `data: { url: 'stations.csv', format: 'csv', crs: 'EPSG:2154' }` |
| LiDAR HD (COPC), EPT, Potree | `addPointCloud`: the CRS of the file, its NGF-IGN69 altitudes raised by the RAF20 geoid |
| 3D Tiles (Bâtiments 3D) | in ECEF, as 3D Tiles are |

Data in metres that names no CRS is taken as longitudes and latitudes: nothing is drawn, and the console says so once.

## Coordinates, grid, north

```ts
import { CoordinatesControl, NavigationControl, SearchControl } from 'isard/ui';

map.addCrsGrid({ crs: 'EPSG:2154' }); // the kilometric grid, labelled, its step fitted to the zoom
map.addControl(new CoordinatesControl({ crs: 'EPSG:2154' }), 'bottom-left'); // the pointer's X and Y; a click copies them
map.addControl(new NavigationControl({ north: 'EPSG:2154' })); // the compass faces Lambert-93's north
map.addControl(new SearchControl({ crs: 'EPSG:2154' })); // "652469 6862035" flies there, as an address does
map.easeTo({ bearing: map.gridNorth('EPSG:2154') }); // Lambert-93's north up
```

- `addCrsGrid({ crs, spacing, color, width, opacity, labels, extent, footprint })`: the CRS's lines every round step
  (1, 2 or 5 times a power of ten, some 150 CSS pixels apart; 40 lines at most an axis), straight in the CRS, curved
  on the map; their coordinates along the view's west and south edges, in kilometres from a step of 1 km. Made again
  as the camera stops. They stay in `extent` (longitudes and latitudes; Lambert-93's area of use by default for
  Lambert-93, the whole view for another CRS), whose box in the CRS is `grid.area`; `footprint` shades that rectangle
  and draws its edge, bent as the map draws it: with Web Mercator's grid beside it (`addCrsGrid({ crs: 'EPSG:3857'
  })`), the two part away from the projection's centre, on the Mercator map and on the globe. `grid.remove()`.
- `gridNorth(crs, lonLat)`: the meridian convergence there, the bearing that puts the CRS's north up: 0 on
  Lambert-93's 3° E meridian, some -5.4° at Brest and 3.4° at Strasbourg.
- `CoordinatesControl({ crs, label, decimals })`: metres for a projected CRS, degrees for `'EPSG:4326'`.
- The search bar reads two numbers: degrees when they are, else coordinates in its `crs` (Lambert-93 by default).
- Any other projected CRS works the same once named (`registerCrs('EPSG:3949', …)`, the CC zones built in).

<LiveExample slug="lambert93" height="480px" />

## A flat view in Lambert-93

`projection: 'EPSG:2154'` (or `map.setProjection('EPSG:2154')`) draws the map itself flat in Lambert-93, as iTowns'
`PlanarView`: France in the shape of a Lambert-93 plan, the grid's north up, the kilometric grid square, the models,
3D Tiles and point clouds on its plane, `map.projected(point)` the easting and northing under the pointer. The CC
zones too (`'EPSG:3942'` to `'EPSG:3950'`), and the overseas territories in their UTM zones (`'EPSG:5490'` for the
Antilles: [A flat view in a UTM zone](./projections#a-flat-view-in-a-utm-zone)). See
[Projections](./projections#a-flat-view-in-lambert-93) for how and its limits; the example above switches its view.
