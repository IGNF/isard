# OGC APIs

The OGC APIs are the web services that follow WFS, WMTS and WMS: plain URLs answering JSON, their documents linked to
each other. isard reads two of them, the features of OGC API - Features and the tiles of OGC API - Tiles, for its
layers.

## Features

`ogcFeatures(url, collection, options)` gives the features of a collection as GeoJSON, for the feature layers
(`addFills`, `addLines`, `addCircles`, `addExtrusions`). `url` is the service's landing page:

::: code-group

```ts [TypeScript]
import { ogcFeatures } from 'isard';

const municipalities = await ogcFeatures('https://ogc-api.nrw.de/lika/v1', 'verwaltungseinheit', {
  filter: "art = 'Gemeinde' AND ueboname = 'Kleve'", // CQL2, the server filtering them
  bbox: [5.8, 51.4, 6.7, 52.0], // west, south, east, north
});

map.addFills({ data: municipalities, color: '#2f6f8f', opacity: 0.45 });
```

```tsx [React]
import { IsardMap, Layer, ogcFeatures, useSource } from 'isard/react';

const municipalities = useSource(ogcFeatures(url, 'verwaltungseinheit', { filter: `ueboname = '${district}'` }));

<IsardMap>{municipalities && <Layer type="fills" data={municipalities} color="#2f6f8f" />}</IsardMap>;
```

```python [Python]
from isard_map import ogc_features

municipalities = ogc_features("https://ogc-api.nrw.de/lika/v1", "verwaltungseinheit", filter="ueboname = 'Kleve'")
m.add_fills(municipalities, color="#2f6f8f", opacity=0.45)  # a GeoDataFrame
```

:::

- `bbox`: the features meeting a box (degrees).
- `filter`: a CQL2 filter (Part 3), as text by default (`filterLang: 'cql2-json'` for JSON):
  `"height > 30"`, `"art = 'Gemeinde' AND name LIKE 'B%'"`, `"S_INTERSECTS(geometry, POINT(2.33 48.87))"`. The
  properties a service filters on are its collection's `queryables`.
- `crs`: the CRS of the coordinates (Part 2), a URI (`'http://www.opengis.net/def/crs/EPSG/0/2154'`); the collection
  names it in its `crs` member and the feature layers reproject it, as for a WFS in Lambert-93.
- `properties`: the properties kept; `count` (default 10 000): at most this many features, `pageSize` (default
  1000) a page, the next pages followed by their `next` links.

## Tiles

A tileset of OGC API - Tiles describes its tiles: their URL template, their levels, their grid. `ogcTiles(url)` reads
it (or a list of tilesets, taking the one in `tileMatrixSet` if given, else its Web Mercator one, the engine's grid,
else the first) into a template in `{z}/{x}/{y}`:

- `ogcMapTiles(url, { tileMatrixSet, attribution })`: a map tileset (images) as a raster layer's options (its URL,
  levels, credits, grid), `map.addRaster(await ogcMapTiles(url))`, the layer's other options added to them
  (`{ ...(await ogcMapTiles(url)), opacity: 0.5 }`);
- `ogcSource(url)`: a tileset as a source of a MapLibre style, given to `map.vectorTiles({ style })`, of the kind its
  metadata says: vector tiles a vector source, images a raster source, a `raster` layer of the style drawing them
  under the vector layers into the same images (`tiles.raster()`): images and vector tiles of OGC APIs in one style.

```ts
map.addRaster(await ogcMapTiles(`${service}/collections/Daraa_mosaic_2019/map/tiles`));
map
  .vectorTiles({
    style: {
      version: 8,
      sources: { roads: await ogcSource(`${service}/collections/TransportationGroundCrv/tiles`) },
      layers: [{ id: 'roads', type: 'line', source: 'roads', 'source-layer': 'TransportationGroundCrv' }],
    },
  })
  .vectors();
```

A map tileset in another tile matrix set than Web Mercator (`WorldCRS84Quad`, `EuropeanETRS89_LAEAQuad`, a
Lambert-93 grid…) is read too: its tile matrix set comes from its `tiling-scheme` link (the
[OGC 2D Tile Matrix Set](https://docs.ogc.org/is/17-083r4/17-083r4.html) in JSON: its CRS, its matrices, the tileset's
limits in it), and `ogcMapTiles` gives it to the raster layer as its `grid`, reprojected by the map as a WMTS in
another CRS is (see [Projections](./projections#rasters-in-another-grid)). Its CRS has to be known (built in, or named by
`registerCrs`). A tile matrix set whose origin is not its top-left corner, or whose rows coalesce tiles
(`variableMatrixWidths`), throws.

```ts
map.addRaster(await ogcMapTiles(`${service}/collections/relief/map/tiles`, { tileMatrixSet: 'WorldCRS84Quad' }));
```

A vector tileset in another tile matrix set is a style's source too, `ogcSource(url, { tileMatrixSet })`: the map's
workers make each Web Mercator tile from the tiles of the level of about its size, every point taken through the
tileset's CRS to longitudes and latitudes, cut to the tile. Its CRS has to be built into isard (Lambert-93 and the CC
zones, the UTM zones, the polar grids, `WorldCRS84Quad`'s longitudes and latitudes…): the workers do not see those named
by `registerCrs`.

```ts
const landUse = await ogcSource('https://ogc-api.nrw.de/lika/v1/collections/nutzung/tiles', {
  tileMatrixSet: 'AdV_25832', // ETRS89 / UTM zone 32N
});
```

See the examples [OGC API - Features](../examples/ogc-features), [OGC API - Tiles](../examples/ogc-tiles) and
[Vector tiles in another grid](../examples/ogc-grid).
