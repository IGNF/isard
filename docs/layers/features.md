# Lines, circles, fills

## Lines

::: code-group

```ts [TypeScript]
map.addLines({
  data,                         // LineString, MultiLineString, the rings of polygons as lines; or a GeoArrow table
  color: (p) => p.color,
  width: [[11, 1.5], [15, 4]],
  dash: [1.5, 1],               // dash and gap in line widths, as line-dasharray
  opacity: 0.9,
});
```

```python [Python]
m.add_lines(
    data,                        # LineString, MultiLineString; the rings of polygons are drawn as lines
    color=prop("color"),
    width=[[11, 1.5], [15, 4]],
    dash=[1.5, 1],               # dash and gap in line widths, as line-dasharray
    opacity=0.9,
)
```
```json [Description]
{
  "type": "lines",
  "data": "https://…/routes.geojson",
  "color": ["get", "color"],
  "width": [[11, 1.5], [15, 4]],
  "dash": [1.5, 1],
  "opacity": 0.9
}
```

:::

The **Description** tab is the layer as a map's description in JSON gives it ([a map in one
object](../guide/map-description)): its data by URL, its styles as [expressions](#styles-as-expressions).

Round caps and joins. Pieces are sorted by square, only the squares in view are drawn; on the relief they stand on the
ground and hills hide them. A translucent layer is drawn through the stencil, so that its joins are not blended twice.
A casing is a wider line under another.

### Lines in space

::: code-group

```ts [TypeScript]
map.addLines({
  data: { type: 'Feature', properties: {}, geometry: { type: 'LineString', coordinates: [[2.3219, 48.8421, 210], [2.3195, 48.8412, 0]] } },
  altitudeReference: 'ground', // or 'sea', 'ellipsoid': the third coordinates as altitudes
  color: '#ffcc33',
  width: 4,
});
```

```python [Python]
line = {"type": "LineString", "coordinates": [[2.3219, 48.8421, 210], [2.3195, 48.8412, 0]]}
m.add_lines(
    {"type": "Feature", "properties": {}, "geometry": line},
    altitude_reference="ground",  # or "sea", "ellipsoid": the third coordinates as altitudes
    color="#ffcc33",
    width=4,
)
```

:::

With `altitudeReference`, each point stands at its third coordinate: metres above the ground (`'ground'`), above the
sea (`'sea'`: the geoid, where the relief is raised by it, as the IGN's), or above the ellipsoid (`'ellipsoid'`, a GNSS
height), the last two scaled with the relief's exaggeration; a point without one at 0. The line goes straight from point to
point in space, drawn in the scene's depth: the buildings, 3D Tiles and hills in front of it hide it, as they hide
what stands on the ground (add it after them). A measure from a roof to the street, a flight path, a cable. Without
`altitudeReference`, the lines lie on the ground and their third coordinates are left out. See
[Measure](../examples/measure).

## Circles

::: code-group

```ts [TypeScript]
map.addCircles({
  data,                         // Point, MultiPoint
  color: '#fff',
  radius: [[10, 1.5], [15, 5]],
  strokeColor: (p) => p.color,
  strokeWidth: 2,
  blur: 0,                      // the share of the circle its edge fades over
  alignment: 'viewport',        // or 'map': lying on the ground
});
```

```python [Python]
m.add_circles(
    data,                        # Point, MultiPoint
    color="#fff",
    radius=[[10, 1.5], [15, 5]],
    stroke_color=prop("color"),
    stroke_width=2,
    blur=0,                      # the share of the circle its edge fades over
    alignment="viewport",        # or "map": lying on the ground
)
```

:::

`blur` is MapLibre's `circle-blur`: the share of the circle, its stroke included, its edge fades over, from 0 (sharp,
the default) to 1 (opaque at its center only, a glow). As MapLibre draws it, the fade ends at the stroke's outer edge,
and the fill fades into the stroke over the same width, inside the radius. One for the layer, changed with
`setStyle({ blur })`; a vector style's circle layers (`vectors()`) take each feature's `circle-blur`. See
[Positions in MGRS](../examples/mgrs).

## Fills

::: code-group

```ts [TypeScript]
map.addFills({ data, color: (p) => p.color, opacity: 0.5 });
```

```python [Python]
m.add_fills(data, color=prop("color"), opacity=0.5)
```

:::

Polygons with their holes (earcut), cut along a grid so that they follow the globe. Over the relief a fill is drawn as
a shadow volume: each polygon lifted into a prism, the ground inside it counted in the stencil, then colored. Each
square of the grid holds its prisms to the ground under it, its lowest and highest as the relief has loaded them (as
the vector tiles' are): their walls cover little of a tilted view. It lies on hills and valleys at any size, exact to
the pixel: a veil as large as the world with a hole for a region costs a few
full-screen passes at most. Features of colors of their own (a value through a ramp, a color each) take each pixel's
feature from a pass over the screen before the frame: the ground point under the pixel (the relief's depth, drawn for
it) found in its square of the grid, then tested against that square's triangles from the last drawn back. As on flat
ground, the last polygon drawn is on top, the polygons disjoint (communes, parcels, zones) or overlapping, whatever the
height of the relief: some 1 ms of GPU in a tilted view of a few dozen polygons over the Alps, one color for the
layer costing nothing more. A vector style's fills (`vectors()`) of data-driven colors are drawn the same way over the
relief, sublayer by sublayer: each tile's triangles of the sublayer cut along a finer grid, the ground point under each
pixel found once, the tile holding it found through the depth and the stencil, each pixel's color read from the last
of its triangles holding it. A sublayer of one color costs nothing more; one of data-driven colors some 8 ms of GPU in a
view of the Alps tilted at 70° (dozens of tiles), as its pass and the relief's depth it reads.

## A WFS followed

A large WFS (the BD TOPO over a city, the cadastre) is not loaded at once: `followWfs` asks for the features of the
tiles in view as the camera moves, a box a tile at one level, and hands them to a layer, as iTowns' `WFSSource` does.

```ts
const buildings = map.addExtrusions({ data: [], height: (p) => p.hauteur ?? 6 });
const followed = map.followWfs(buildings, { typeName: 'BDTOPO_V3:batiment', zoom: 16 });
// buildings.properties(): the buildings drawn (a fill, line or circle layer: layer.features());
// followed.pending: tiles still asked for; followed.stop()
```

- `zoom` (default 15): the level of the tiles asked for; a box of that level each, at most 48 of them, the nearest
  first, within three times the distance from the camera to the view's center, whatever the map's quality (beyond,
  nothing is asked: the view's horizon stays empty).
- `url`: another WFS 2.0 with GeoJSON output (default the Géoplateforme's); `count` features a tile at most (5000),
  `srsName` (the layer reprojects), `params` for the rest of the request (`CQL_FILTER`, `PROPERTYNAME`).
- The tiles left behind: their requests cancelled; `kept` tiles (64) stay loaded to come back to; the layer gets the
  features of the tiles in view, one feature once by its id where it crosses tiles.
- It stops with the layer (`layer.remove()`), or with `followed.stop()`.

<LiveExample slug="wfs-tiles" height="440px" />

## Files, other CRSs and formats

::: code-group

```ts [TypeScript]
import { geoplateformeWfs } from 'isard/geoplateforme';
import { reproject } from 'isard/projections';

map.addFills({ data: await geoplateformeWfs('BDTOPO_V3:batiment', box, { srsName: 'EPSG:2154' }) });
map.addLines({ data: reproject(data, 'EPSG:32631') });
// A file: the layer reads it itself, in a worker, and draws once it is read
map.addLines({ data: { url: 'walk.gpx', format: 'gpx' } });
map.addFills({ data: { bytes: new Uint8Array(await file.arrayBuffer()), format: 'kml' } }); // a dropped File's bytes
map.addFills({ data: { url: 'counties.topojson', format: 'topojson', name: 'counties' } });
map.addFills({ data: { url: 'batiments.zip', format: 'shapefile' } }); // a zip, or the .shp's URL (example: A Shapefile)
const stations = map.addCircles({ data: { url: 'stations.csv', format: 'csv' } });

await stations.whenLoaded(); // read and drawn
stations.features(); // its features in longitudes and latitudes, with their properties
```

```python [Python]
from isard_map import geoplateforme_wfs

projections = m.module("isard/projections")

m.add_fills(geoplateforme_wfs("BDTOPO_V3:batiment", box, srs_name="EPSG:2154"))  # a frame with its CRS
m.add_lines(projections.reproject(data, "EPSG:32631"))
m.add_lines({"url": "walk.gpx", "format": "gpx"})  # the layer reads the file
m.add_fills({"url": "counties.topojson", "format": "topojson", "name": "counties"})
m.add_circles({"url": "stations.csv", "format": "csv"})
```

:::

A collection whose legacy `crs` member names another CRS is reprojected by the layers; `reproject(data, crs)` does it
for data without one ([projections](../guide/projections#geojson-in-another-crs)). The lines, circles and fills also
take a file as `data`, and read it themselves, in a worker, off the page (their own XML reader: no `DOMParser`
needed). The layer starts empty and draws once the file is read; `layer.whenLoaded()` resolves then (and rejects if the
file cannot be read), and `layer.features()` gives the features, in longitudes and latitudes with their properties, for
`setValues` or for `addSymbols({ data: layer.features() })` (the symbols take GeoJSON only). Two layers of different
kinds on one file read it twice.

| `data` | |
|---|---|
| `url` | the file's URL; a Shapefile's: its `.zip`, or its `.shp` (the `.dbf`, `.prj` and `.cpg` beside it fetched too) |
| `bytes` | the file's bytes (a dropped `File`'s `arrayBuffer()`); a Shapefile's: its zip archive |
| `parts` | a Shapefile's parts given one by one: `{ shp, dbf?, prj?, cpg? }` (bytes, and the texts of the `.prj` and `.cpg`) |
| `format` | `'geojson'`, `'kml'`, `'gpx'`, `'csv'`, `'topojson'` or `'shapefile'` |
| `crs` | the file's CRS when it does not say (a CSV, a KML: longitudes and latitudes by default), or over what it says (a `.prj`, GeoJSON's `crs`) |
| `lon`, `lat`, `wkt`, `delimiter` | a CSV's columns and separator (found from its header by default) |
| `name` | a TopoJSON's object (the first by default), or the Shapefile of that base name in a zip of several |

What each format gives:

| | |
|---|---|
| `kml` | the placemarks (in folders or not): points, lines, polygons with holes, `MultiGeometry` (a Multi… of one type, else a GeometryCollection), `gx:Track`; `name`, `description`, `ExtendedData` (`Data`, `SimpleData`) as properties, the colors of their style (inline, `styleUrl`, `StyleMap`) as `stroke`, `stroke-opacity`, `stroke-width`, `fill`, `fill-opacity`, `marker-color` (KML's `aabbggrr` turned into CSS colors) |
| `gpx` | waypoints as points (with `time`), routes and tracks as lines (a track of several segments as a multi-line), altitudes as the third coordinate, `name`, `desc`, `type`… as properties, the times of the points as `times` |
| `topojson` | the features of an object (the first by default): arcs decoded (quantization, deltas) and stitched, ids and properties kept |
| `shapefile` | points, lines, polygons (holes in their outer rings), altitudes of its Z, in the file's unit (left out: ESRI's no-data, under -10³⁸, the -1000 m of a BD TOPO object without Z, and -9999); the `.dbf`'s attributes in the encoding its `.cpg` or `.cst` names (else UTF-8, else Windows-1252), numbers, logicals, dates as `YYYY-MM-DD`; reprojected from its `.prj` |
| `csv` | a feature a row: a point from its longitude and latitude columns (`lon`, `lng`, `longitude`, `x`… by default; decimal commas read), or the geometry of its WKT column (`wkt`, `geometry`, `geom`…); the other columns as properties, numbers where they read as one (a code with leading zeros kept as text); the separator found from the first line; reprojected from `crs` |

`isard/formats` keeps `crsOfWkt(wkt, { axisOrder })`: the CRS of a `.prj`: its EPSG code, Lambert-93 by its ESRI name, a Lambert Conformal Conic or Transverse Mercator from its parameters on WGS 84's datum (in metres), longitudes and latitudes on it; latitude-first axes swapped only with `axisOrder` (a WFS's output, a shapefile whose `.prj` says so); undefined for another datum (ED50, OSGB36, the NTF), US feet or another method (`registerCrs` names it, then `{ crs }`).

A KML style is a set of properties, for the layer's style functions:
`map.addLines({ data, color: (p) => String(p.stroke ?? '#333'), width: (p) => Number(p['stroke-width'] ?? 2) })`.

<LiveExample slug="geojson" height="440px" />

## GeoArrow tables

The lines, circles and fills take a [GeoArrow](https://geoarrow.org) table as well as GeoJSON: an Arrow table as
apache-arrow's `Table` holds it (made by the application, by DuckDB-Wasm, or read from a GeoParquet file by
parquet-wasm). isard reads its buffers itself and does not depend on apache-arrow: an application that has no Arrow
table pays nothing for it.

```ts
import { tableFromIPC } from 'apache-arrow';

const parcels = tableFromIPC(await (await fetch('parcels.arrow')).arrayBuffer());
const fills = map.addFills({ data: parcels, color: ['match', ['get', 'kind'], 'forest', '#2b8a3e', '#adb5bd'] });

fills.featureAt(42);   // a feature as GeoJSON, its properties read from the columns
fills.toGeoJson();     // the whole layer as a FeatureCollection
fills.setData(next);   // another table (or GeoJSON)
```

- The geometry column: the first with a GeoArrow extension, `geoarrow.point`, `.linestring`, `.polygon`,
  `.multipoint`, `.multilinestring`, `.multipolygon` (coordinates interleaved or separated, with or without z) or
  `.wkb`; else the primary column a GeoParquet file's `geo` metadata names. Circles take points and multipoints,
  lines lines, multilines and the rings of polygons, fills polygons and multipolygons; another raises an error.
- Its CRS: longitudes and latitudes, or a projected CRS isard knows (`EPSG:2154`, the UTM zones…, as a string or
  PROJJSON), read into Mercator once.
- The other columns are the features' properties, for the styles' functions and expressions, the filter, `time`,
  picking and the export: numbers, strings and dictionaries read from their buffers, the other types value by value.
- Lighter than the same GeoJSON: no object per feature in the page. A million fills take a third of the JavaScript
  heap their GeoJSON takes, and the page's part of adding them half the time (the engine's part, their triangles,
  the same: `bun run perf features`).
- The layer keeps the table in columns (`FeatureColumns`, GeoArrow's layout, positions in Mercator): see
  [the architecture](../architecture#feature-layers-in-columns). GeoParquet is read by
  the application (parquet-wasm) into a table; Python's maps take GeoJSON only.

## Styles as expressions

A feature layer's style takes, for each feature, a value, a function of its properties (`(p) => p.color`), or a
MapLibre expression of them, as a JSON description holds it: `["get", "color"]`, `["match", ["get", "kind"], "river",
"#36c", "#999"]`, `["*", ["get", "lanes"], 2]`. `filter` takes a predicate or a MapLibre filter expression
(`["==", ["get", "kind"], "river"]`). The expressions are evaluated once per feature, on its properties, its
`["geometry-type"]` (`Point`, `LineString`, `Polygon`, a multi geometry's as its parts') and its `["id"]` (a whole
number, or a text that writes one, as MapLibre keeps them; else none), by the evaluator of the vector basemaps'
styles: a size that follows the zoom is given as stops (`[[10, 1], [16, 6]]`), not with `["zoom"]`. As in MapLibre, a
feature without a property the expression needs (`["get", "size"]`, `["*", ["get", "lanes"], 2]`, `["<", ["get",
"lanes"], 2]`) takes the style's default value (a circle's radius of 5), and a filter leaves it out. `["*",
["coalesce", ["get", "lanes"], 1], 2]` gives it a value of its own.

A function that gives `null` or `undefined` takes the default too. Two are left out instead of
drawn with a made-up size: a building whose `height` has no value, a volume whose `floor` or `ceiling` expression has
none. An operator isard does not know (`within`) is reported once in the console: it has no value, is false
in a condition, and the rest of the expression is evaluated; a property missing there is still an error.

```ts
map.addLines({
  data,
  color: ['match', ['get', 'kind'], 'motorway', '#c0392b', '#7f8c8d'],
  width: [[10, 1], [16, 6]],
  filter: ['==', ['get', 'open'], true],
});
```
