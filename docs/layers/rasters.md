# Rasters

::: code-group

```ts [TypeScript]
map.addRaster({ url: 'https://…/{z}/{x}/{y}.png', minZoom: 6, maxZoom: 17, opacity: 0.55, saturation: 1 });
```

```python [Python]
m.add("raster", url="https://…/{z}/{x}/{y}.png", min_zoom=6, max_zoom=17, opacity=0.55, saturation=1)
```

```json [Description]
{ "type": "raster", "url": "https://…/{z}/{x}/{y}.png", "minZoom": 6, "maxZoom": 17, "opacity": 0.55, "saturation": 1 }
```

:::

The **Description** tab is the layer as a map's description in JSON gives it, in its `layers`
([a map in one object](../guide/map-description)).

Any XYZ / WMTS tiles in Web Mercator, a WMS with `{bbox}`, tiles in longitudes and latitudes
([below](#equirectangular-tiles)), or tiles and WMS images in another CRS: Lambert-93, UTM… ([below](#other-grids)). All the tiles of a layer share a texture array (a fixed pool, recycled least
recently used first); consecutive raster layers are composited in one pass. A loading tile is replaced by its nearest
loaded ancestor, coarse tiles load first, transient errors are retried past the HTTP cache, missing tiles (404) are
covered by their ancestor.

`ground: false` keeps a raster off the ground: its tiles still load as the ground's would, for the 3D layers it is
draped on ([3D Tiles](./tiles3d#rasters-draped-on-them)), a solar potential on the roofs only.

`setStyle({ opacity, saturation })` changes the look (`saturation` 0 grey, 1 the original colors). `attribution` (HTML)
is credited by the attribution control while the layer is on the map. `time` makes it follow the map's clock: `{time}`
in `url` replaced by the time it shows, the tiles of the time before drawn until those of the new one replace them
(see [Time](../guide/time)).

## Within an area

`mask` shows a raster within polygons only, or `outside` them: a nautical chart at sea and the orthophotos on land, a
detailed survey within its footprint. The polygons are a GeoJSON geometry, a feature or features in longitudes and
latitudes (other geometries ignored): each polygon's holes are left out, and polygons that overlap are joined (their
union kept), as communes or parcels side by side or a footprint drawn twice.

::: code-group

```ts [TypeScript]
const land = await geoplateformeWfs('ADMINEXPRESS-COG.LATEST:commune', [-2.2, 48.55, -1.85, 48.72]);
const chart = map.addRaster({
  ...geoplateformeWmts('GEOGRAPHICALGRIDSYSTEMS.COASTALMAPS', { matrixSet: 'PM_6_16' }),
  mask: { polygons: land, outside: true },
});

chart.setMask({ polygons: land }); // the chart on the land; undefined: everywhere
```

```python [Python]
land = geoplateforme_wfs("ADMINEXPRESS-COG.LATEST:commune", (-2.2, 48.55, -1.85, 48.72))
chart = m.add_raster(
    m.module("isard").geoplateforme_wmts(
        "GEOGRAPHICALGRIDSYSTEMS.COASTALMAPS", matrix_set="PM_6_16", min_zoom=6, mask={"polygons": land, "outside": True}
    )
)
```

:::

The mask is applied once a tile, as it arrives, in the GPU memory the layer's tiles are kept in: a tile it leaves out
is not fetched, a tile it keeps whole is drawn as it arrives, a tile its edges cross has its pixels left out cleared
(each polygon's rings counted in a stencil, the polygons joined in it; nothing per frame). The ground, the stand-ins of loading tiles and the 3D layers a
raster is draped on show the same cut, as sharp as the tiles' pixels: past the raster's `maxZoom`, its tiles stretched,
the edge stretches with them. `setMask` loads the layer's tiles again. [Example](../examples/raster-mask).

### A mask from data on the map

The mask can also come from data already on the map:

- the polygons of a vector tiles' source layer: `mask: { vectorTiles, layer, filter }` (a coastline, the sea, a
  municipality; `filter` a MapLibre filter of its features);
- another raster layer: `mask: { raster }`, shown where its tiles are opaque (a survey's footprint, a layer's
  coverage), or `mask: { raster, range, encoding }`, where its altitudes lie in `range` (land and sea from a relief's
  PNG tiles, `'terrarium'` or `'mapbox'`).

```ts
const tiles = map.vectorTiles(); // OpenFreeMap's, as the basemap's
chart.setMask({ vectorTiles: tiles, layer: 'water' }); // the chart on the sea and the rivers
const relief = map.addRaster({ url: 'https://…/terrarium/{z}/{x}/{y}.png', maxZoom: 15, opacity: 0 });
ortho.setMask({ raster: relief, range: [5, 9000] }); // the orthophotos above 5 m
```

A mask is not a display: the other raster layer or the vector tiles hidden (`setVisible(false)`) still cut the layer,
their tiles loaded for that.

Another raster layer cuts the layer in the engine, where it is drawn: the ground composes its raster layers
into a page a tile, and the masked layer is drawn into the page through the
other layer's tile there (its alpha, or its colors read as altitudes and tested against `range`, both bounds kept;
past the other layer's `maxZoom`, its ancestor's part). Nothing is fetched twice and nothing is done per frame: a page
is composed again only when a tile of either layer changes. The other layer is a layer of the map, loaded as the view
asks (`opacity: 0` hides it); its own mask counts, and where it has no tile loaded the masked layer is not drawn. Both
layers may be in any grid, a COG included. The 3D layers the masked raster is draped on (`drape`) show the same cut,
from pages composed for them. `setMask` with another raster, range or side loads nothing again.

A vector tiles' layer cuts the layer in the same place: the engine draws the source layer's polygons into a page of
their own for each page of the ground, as it draws a `vectors()` layer's fills there, and the masked layer is drawn
through it. The edge is as sharp as the ground's pages at every zoom, past the raster's `maxZoom` too, and follows the
polygons of the vector tiles' level. The raster is not drawn where the vector tiles are still loading; where their source
has no tile, there are no polygons. All the raster's tiles in view are fetched, and it may be in any grid. The other side
of the same polygons (`outside`) loads nothing again.

## PMTiles

::: code-group

```ts [TypeScript]
map.addRaster({ url: 'pmtiles://https://…/satellite.pmtiles', maxZoom: 19 });
await map.addPmtiles({ url: 'https://…/archive.pmtiles' });   // raster or vector, as its header says
```

```python [Python]
m.add("raster", url="pmtiles://https://…/satellite.pmtiles", max_zoom=19)
m.add_pmtiles(url="https://…/archive.pmtiles")  # raster or vector, as its header says
```

:::

A [PMTiles](https://docs.protomaps.com/pmtiles/) archive (v3): one file of tiles, read by HTTP range requests, with
no tile server. Its header and root directory come in one request, the leaf directories as needed (kept: 64 per
archive), then each tile in its own range; gzipped directories and tiles are decompressed by the browser
(`DecompressionStream`; brotli and zstd archives are refused). Past the archive's deepest level, its tiles are drawn
magnified. The server must answer ranges (`206`) and allow them across origins (CORS); a server sending a whole file
of up to 64 MB instead is read from memory. `blob:` URLs work too: a file dropped on the page.

`map.addPmtiles({ url, kind, style, opacity, size, attribution })` reads the header first: images (PNG, JPEG, WebP,
AVIF) give a raster layer, vector tiles a [vector source](../guide/basemaps#vector-tiles-of-your-own-style) drawn with
`style`, or by default `basicStyle` of the archive's layers (`vector_layers` of its metadata): each layer's polygons,
lines and points in a color, the `name` of points as labels. The archive's `attribution` is credited, as text.
`archiveDescription('pmtiles://https://…/archive.pmtiles')` gives what the archive holds without adding it: the type of
its tiles, its levels, its bounds (to frame the map on it) and its metadata; an `mbtiles://` file's too.

## MBTiles

::: code-group

```ts [TypeScript]
await map.addMbtiles({ url: 'https://…/area.mbtiles' });      // raster or vector, as its metadata says
map.addRaster({ url: 'mbtiles://https://…/area.mbtiles' });   // its images, as a raster layer
await map.addMbtiles({ url: URL.createObjectURL(file) });     // a file dropped on the page
```

```python [Python]
m.js.add_mbtiles(url="https://…/area.mbtiles")
```

:::

An [MBTiles](https://github.com/mapbox/mbtiles-spec) file is a SQLite database of tiles, carried as a file on networks
without a tile server. isard reads it in place, with no SQLite library: only the database pages a tile needs, by range
requests of its URL (a `blob:` URL of a dropped file is read whole, it is local). A tile is found through the file's
index on its level and position, in the `tiles` table or in the tables of a deduplicated file (`map` and `images`, or
Planetiler's `tiles_shallow` and `tiles_data`); a `tiles` view over other tables is an error. Its overflow pages are
read in one request. Rows are counted from the south, as the format says, and gzipped vector tiles are ungzipped. A
server ignoring ranges has the whole file read once, up to 64 MB; over that, an error. A file (MBTiles, PMTiles,
GeoPackage or COG) replaced on its server while the page is open is read with its old index until the page is reloaded.

`map.addMbtiles({ url, kind, style, opacity, size, attribution })` reads the `metadata` table first. `format: pbf` gives
vector tiles, read in the map's workers (`mbtiles://` style sources) and drawn with `style`, or by default `basicStyle`
of the layers in its `json` metadata; other formats give a raster layer. Its `attribution` is credited, as text.

## GeoPackage

::: code-group

```ts [TypeScript]
await map.addGeoPackage({ url: 'https://…/area.gpkg' });          // its tile tables, reprojected from their grids
const roads = await openGeoPackage('https://…/area.gpkg').features('roads'); // GeoJSON, longitudes and latitudes
map.addLines({ data: roads, color: '#c0392b' });
```

```python [Python]
m.js.add_geo_package(url="https://…/area.gpkg")
roads = m.module("isard").open_geo_package("https://…/area.gpkg").features("roads")
m.js.add_lines(data=roads, color="#c0392b")
```

:::

A [GeoPackage](https://www.geopackage.org) (OGC 12-128, the files of the DGIWG profile) holds rasters and features in
one SQLite file. isard reads it in place, as an [MBTiles](#mbtiles) file: only the pages it needs, by range requests.

- **Tiles**: `map.addGeoPackage({ url, tables, opacity, attribution })` adds each tile table (all of them by default,
  in the order of `gpkg_contents`) as a raster layer. A table keeps its own grid and CRS (`gpkg_tile_matrix_set`,
  `gpkg_tile_matrix`), which the map reprojects into Web Mercator as it does a WMTS in another tile matrix set. Its
  tiles are read by the archives module (`gpkg://` URLs), natively by the engine.
- **Features**: `openGeoPackage(url).features(table)` gives a feature table as GeoJSON in longitudes and latitudes:
  its geometry column's blobs (a `GP` header, then WKB with Z and M) and its other columns as properties, reprojected
  from the table's CRS. A property has its column's name exactly as the file writes it, capitals, accents and spaces
  included: a column `NOM` is read by `['get', 'NOM']` or `properties.NOM`, `"Nom commune"` by `['get', 'Nom commune']`.
  A style, a filter or a label asking for `nom` finds nothing, without an error (versions before this one gave the names
  in lower case, cut at their first space).
- **CRS**: an EPSG code of `gpkg_spatial_ref_sys` that isard has built in, else its WKT definition.
- **Reading more**: `openGeoPackage(url)` also gives `contents()` and `crs(srsId)`.
- **Elevations** (the tiled gridded coverage extension, OGC 17-066r1): the relief or one of its sources,
  `terrain: { url: 'https://…/mnt.gpkg' }` (`format: 'geopackage'` for a URL without its extension). The file's first
  table of elevations is read by range requests in its own grid and CRS (`crs` for one isard does not know): PNGs of
  16-bit integers, with the scale and offset of each tile and of the table, or TIFFs of 32-bit floats. The values are
  taken as metres: the unit the file may declare (`uom`) is not read, a file in feet is to be converted first. The
  table's no-data value is left to the sources under it. As GDAL, isard reads every cell's value at its center, whatever
  the file's `grid_cell_encoding`.

## NITF, CADRG and CIB

::: code-group

```ts [TypeScript]
await map.addNitf({ url: 'https://…/frame.ntf' });          // each image placed by its corners
await map.addNitf({ url: URL.createObjectURL(file) });       // a file dropped on the page
```

```python [Python]
m.js.add_nitf(url="https://…/frame.ntf")
```

:::

`map.addNitf({ url, images, opacity, attribution })` reads a NITF file (2.1, MIL-STD-2500C; NSIF 1.0, STANAG 4545; 2.0,
MIL-STD-2500A) whole and
adds each of its images with corners as a raster layer. An image is placed by its four corners (IGEOLO, geographic
or decimal: the centers of its corner pixels, as GDAL reads them), or a frame's coverage section; its pixels are
mapped to them bilinearly, and the engine reprojects that grid as it does a WMTS's. Coarser levels are averaged from
the image's blocks, so a frame shows at any zoom. The reader is isard's Rust one (`isard-graphic-engine`'s
`formats::nitf`, `isard-layers`' `xyz::nitf`), the native applications' too (`isard-native --nitf`).

| Compression | What is read |
|---|---|
| `NC`, `NM` | 8-bit samples: one band (grey, or colors through its look-up tables) or three (RGB), by pixel, block, row or band |
| `C3`, `M3` | JPEG blocks, each a JPEG image of its own |
| `C4`, `M4` | CADRG and CIB frames (vector quantization, MIL-PRF-89038 and 89041): their RPF sections found through the `RPFHDR` extension of the file's user-defined or extended header, 6 × 6 subframes of 12-bit codes into 4 × 4 kernels, into the band's colors |

Masked images (`NM`, `M3`, `M4`) leave out their blocks marked missing. The blocks are decoded in the map's workers
and kept. A CADRG or CIB product is many frames, one file each: add each frame (its `A.TOC` is not read yet). Other
compressions (JPEG 2000 `C8`, bi-level `C1`) are not read: such an image is left out with a warning, and is an error
when it is the file's only one or one asked for (`images`). `addRaster` takes such an image itself: the `url`, `grid`
and `corners` of a grid known by its four corners alone.

## Cloud-Optimized GeoTIFF

::: code-group

```ts [TypeScript]
map.addRaster({ url: 'https://…/ortho.tif' });                                // its colors, those of its palette too
map.addRaster({ url: 'https://…/dem.tif', ramp: [[0, '#2f6b3a'], [3000, '#ffffff']] }); // one sample colored
map.addRaster({ url: 'https://…/swiss.tif', crs: proj4('EPSG:2056') });        // a CRS not built in
```

```python [Python]
m.add("raster", url="https://…/ortho.tif")
m.add("raster", url="https://…/dem.tif", ramp=[[0, "#2f6b3a"], [3000, "#ffffff"]])
```

:::

A [Cloud-Optimized GeoTIFF](https://cogeo.org) (`.tif`, `.tiff`): one file read by HTTP range requests, with no tile
server. Its head (the first 64 KiB, where a COG keeps its directories) gives its levels, the full image and its
overviews, tiled; each Web Mercator tile of the map takes the overview of its pixel size, its tiles read in ranges
and decoded in the map's workers, then reprojected by the GPU as [other grids](#other-grids) are (natively the engine
reads the file itself). Its CRS comes from its GeoTIFF keys
(Lambert-93, the CC zones, UTM, longitudes and latitudes, those registered), or `crs`.

- Tiles compressed with Deflate, LZW, JPEG, WebP or not at all, their predictors (horizontal, floating point); bytes,
  integers of 16 or 32 bits and floats of 32 or 64 bits; TIFF and BigTIFF, either byte order. Not read, with an error
  saying so: 16-bit floats, 64-bit integers, separate planes, a rotation, striped images (not a COG), ZSTD and LERC,
  CMYK, YCbCr (but in a JPEG tile) and Lab colors.
- RGB as it is, a fourth band its alpha only when the file says so (`ExtraSamples`: else a near infrared, not shown);
  its no-data value (GDAL's) transparent.
- A palette as its colors (without its color map, an error); grey where 0 is white, inverted.
- One sample (elevations, a simulation's values) colored by `ramp`, `[[value, color], …]` in its units; by default
  grey, from the least to the greatest value of its coarsest overview (bytes grey as they are).

The relief can be a COG too: `terrain: { url: 'https://…/dem.tif' }` (see [relief](../guide/basemaps#relief)). See
the example [Cloud-Optimized GeoTIFF](../examples/cog).

## Blank tiles

Some servers answer a tile without data with an image rather than a 404. `blankTiles` lists such images, each its
byte length and the FNV-1a (64 bits) of its bytes: a tile answered with one counts as no tile, the coarser tile
standing in. Only a body of one of these lengths is hashed; a uniform tile of the same length (the sea) has other
bytes.

The Géoplateforme's WMTS (`data.geopf.fr/wmts`) is known to the map, whatever builds its URL: it sends a white image
past the edge of a layer's data inside its extent (Switzerland and Italy at level 13 and over in the orthophotos, the
sea round Corsica), and pads with the same white the orthophotos' tiles its edge crosses. Such a partly white tile (a
run of 32 white pixels along one of its edges, from level 13) is no tile either: the coarser tile stands in for all of
it. Its edges are read off the page's main thread: in a browser, the map's decoding workers decode those tiles and read
their edges (the other tiles are decoded as before, at no cost); natively, from the decoded image. A map without
workers (`workers: false`) draws them as they come, white part included.

```ts
map.addRaster({ url: 'https://…/{z}/{x}/{y}.jpg', blankTiles: [{ bytes: 1651, fnv1a: '941c1842db20164b' }] });
```

## Tiles drawn by your code

```ts
map.addRaster({
  url: '',
  size: 512,                             // sharper: the textures of the pool
  loader: async (z, x, y, signal) => {    // an ImageBitmap of size × size, null for nothing there
    const canvas = new OffscreenCanvas(512, 512);
    drawTile(canvas.getContext('2d'), z, x, y);
    return createImageBitmap(canvas.getContext('2d').getImageData(0, 0, 512, 512));
  },
});
```

The vector basemaps are not drawn this way: the engine draws them as geometry ([basemaps](../guide/basemaps)). In Python, this needs page-side code: see `js()` in [The whole API](../python/api).

## Equirectangular tiles

::: code-group

```ts [TypeScript]
map.addRaster({ url: 'https://trek.nasa.gov/tiles/Moon/EQ/…/default028mm/{z}/{y}/{x}.jpg', grid: 'equirectangular', maxZoom: 8 });
```

```python [Python]
m.add(
    "raster",
    url="https://trek.nasa.gov/tiles/Moon/EQ/…/default028mm/{z}/{y}/{x}.jpg",
    grid="equirectangular",
    max_zoom=8,
)
```

:::

Tiles in longitudes and latitudes (Plate Carrée, EPSG:4326-like): two 256 px tiles side by side at level 0, rows from
the north, as NASA's Trek WMTS and the WorldCRS84Quad grid. They are reprojected by the engine into the Web Mercator
tiles it draws, as any [other grid](#other-grids); `minZoom` and
`maxZoom` are levels of the source grid, drawn one Mercator level finer (the last level of the service: 8 for the Moon's LRO mosaic, 7
for the Viking mosaic of Mars, from the `TileMatrix` list of its `WMTSCapabilities.xml`). The source tiles are fetched
with CORS and kept for the neighbouring tiles.

## Other grids

::: code-group

```ts [TypeScript]
map.addRaster(geoplateformeWmts('GEOGRAPHICALGRIDSYSTEMS.PLANIGNV2.L93', { matrixSet: '2154_10cm_6_20', format: 'image/jpeg' }));
map.addRaster({ url, grid: await wmtsGrid(capabilitiesUrl, 'LAYER', { matrixSet: 'MATRIXSET' }) });
map.addRaster({ url: '…&CRS=EPSG:2154&BBOX={bbox}&WIDTH={width}&HEIGHT={height}', grid: { crs: 'EPSG:2154', matrices: [] } });
```

```python [Python]
isard = m.module("isard")

m.add_raster(
    isard.geoplateforme_wmts("GEOGRAPHICALGRIDSYSTEMS.PLANIGNV2.L93", matrix_set="2154_10cm_6_20", format="image/jpeg")
)
m.add_raster(url=url, grid=isard.wmts_grid(capabilities_url, "LAYER", matrix_set="MATRIXSET"))
m.add("raster", url="…&CRS=EPSG:2154&BBOX={bbox}&WIDTH={width}&HEIGHT={height}", grid={"crs": "EPSG:2154", "matrices": []})
```

:::

A `grid` in another CRS: the tile matrices of a WMTS (`matrices`: resolution, origin, tile size per level, `{z}` the
level's `id`), or none for a WMS asked for each tile's box in that CRS. Each Web Mercator tile is planned by the
engine (a mesh of control points projected into the source CRS, the source level of the same pixel size) and drawn by
the GPU from the source tiles it spans, sampled through the mesh, without seams; the last 96 source tiles stay decoded
for the neighbouring tiles. The CRSs, the WMTS
capabilities, plugging proj4 and the limits: [Projections](../guide/projections).
