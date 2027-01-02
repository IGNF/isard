# Point clouds

::: code-group

```ts [TypeScript]
const lidar = map.addPointCloud({
  url: 'https://data.geopf.fr/telechargement/download/LiDARHD-NUALID/…/LHD_FXX_0652_6862_PTS_LAMB93_IGN69.copc.laz',
  colorBy: 'classification', // 'rgb' | 'classification' | 'elevation' | 'intensity'
  edl: true,
  pointBudget: 2_000_000,
});
lidar.setStyle({ colorBy: 'elevation', classifications: { 66: { visible: false } } });
lidar.getStyle(); // the current style, a PointCloudStyle
lidar.stats(); // { points, nodes, loaded, inFlight, gpuMb, known, files }
lidar.info(); // { points, format, wkt, center, altitudes } once the head of the file is read
await map.pickFeature(point, { layers: [lidar] }); // feature: a Point, properties { classification, intensity, altitude… }
```

```python [Python]
lidar = m.add_point_cloud(
    url="https://data.geopf.fr/telechargement/download/LiDARHD-NUALID/…/LHD_FXX_0652_6862_PTS_LAMB93_IGN69.copc.laz",
    color_by="classification",  # "rgb" | "classification" | "elevation" | "intensity"
    edl=True,
    point_budget=2_000_000,
)
lidar.set_style(color_by="elevation", classifications={"66": {"visible": False}})
lidar.stats(then=print)  # { points, nodes, loaded, inFlight, gpuMb, known, files }
lidar.info(then=print)  # { points, format, wkt, center, altitudes } once the head of the file is read
# feature: a Point, properties { classification, intensity, altitude… }
m.pick_feature(point, {"layers": [lidar]}, then=print)
```

:::

COPC here; [EPT](#ept) and [Potree](#potree) below:

- **COPC** (Cloud Optimized Point Cloud: a LAZ 1.4 file whose points are grouped in the nodes of an octree, each node a
  compressed chunk read by an HTTP range request): the IGN distributes [LiDAR HD](../guide/geoplateforme#lidar-hd) so,
  and PDAL, Entwine and untwine write it. Point formats 6, 7 and 8 (7 and 8 with colors), its hierarchy read page by
  page as the view reaches it. The server must answer range requests (`206`) and allow the `Range` header across
  origins (CORS).

A 3D Tiles point cloud (`.pnts`, glTF points in a `tileset.json`) is drawn by the [3D Tiles](./tiles3d) layer:
`addTiles3d({ url, pointSize, maxScreenSpaceError })`. `addPointCloud` refuses a `tileset.json`.

## Loading

The octree's nodes are taken by priority (the nearest, the coarsest and those near the middle of the screen first)
under a point budget, as in Potree. Each is refined while the spacing of its points covers more than
`maxScreenSpaceError` pixels (1.5), where Potree goes by the size of the node on the screen, until
`pointBudget` points are selected (3 000 000). Points refine additively: a node's points stay under its children's. The nodes in view are requested in that order, their downloads aborted when
they leave the selection; past the map's GPU memory budget ([`memory`](../guide/devices#gpu-memory)), shared with the
other layers' tiles, the nodes least recently drawn are unloaded.

The heads, the hierarchy pages and the chunks are fetched and decoded in the decoding workers, by the point cloud
module (its downloads and the LAZ decoder, the `laz` crate, Apache-2.0), some 84 KB gzipped, downloaded with the first
point cloud; the engines do not hold it. With `workers: false` the page runs the same tasks itself. A server that
turns requests away for their number (`429`, `503`) slows the cloud's requests down: none for a second, then fewer at
once; the Géoplateforme, which allows 10 requests a second, is asked 8 times a second at most, as
is any cloud given in several files (`requestsPerSecond` for another number).

Natively (the same Rust crates without a browser: the [native application](https://github.com/IGNF/isard/tree/main/apps/native)),
a cloud is read the same way, COPC, EPT and Potree (2.0, 1.x) alike: its head, its hierarchy pages and its nodes by
range requests through the application's
network (`isard_system::native::Network`, which answers a range with `206` and gives a `429`'s `Retry-After`), its nodes
decoded off the frame's thread by decoding threads standing for the workers, with the workers' code
(`isard_layers::lidar::points`). Its CRS is read from the file as in a browser, the one built in
(`add_point_cloud(urls, (resolve, crs))`: `resolve` the application's own when it is not built in, its inverse and
code; `crs`, a `PointCloudCrs`, the geoid, the vertical scale and offset over the file's); its style typed
(`set_point_cloud_style`, the page's `PointCloudStyle`: the classes over the default ones, the ramp); its counters, description and points picked as the page's
(`point_cloud_stats`, `point_cloud_info`, `point_cloud_point`: the hit's node and index). Its points are listed by
the layer (`lidar::layer::draw`), their Eye-Dome Lighting by the graphic engine (`isard_graphic_engine::renderer::edl`),
and drawn by wgpu and Metal alike.

## A survey cut in tiles

A survey of a whole country comes in many COPC files, each a tile (the IGN's LiDAR HD: some 550 000 tiles of a
square kilometre over France, with no file above them). One layer takes them all, as nodes of one tree
(`isard_layers::lidar::source`), as a 3D Tiles tileset holds its external tilesets: under its root, the cells of a
fixed zoom, each cell's content its files (`files` called with the cell's box, for each cell of zoom `minZoom`, 14 by
default, the view reaches), each file a footprint opened once it counts on screen (its error the spacing its side
gives), its head then its hierarchy pages and nodes. The browser's engine and the native one alike
(`set_point_cloud_files`, its `FilesSource`). Every file open is traversed as one by the graphic engine's streaming:
one `pointBudget`, one rate of requests, the screen's middle first. A file that leaves the view has its requests
stopped, its nodes off the GPU as the memory budget asks.

```ts
map.addPointCloud(lidarHd()); // LiDAR HD over France: its files open from about zoom 14
map.addPointCloud({
  files: async (bbox, { signal }) => myIndex(bbox, signal), // [{ url, bbox }], for each cell of zoom 15
  minZoom: 15,
});
```

`lidarHd(options)` finds the tiles of LiDAR HD in the vector tiles of their footprints, those cartes.gouv.fr shows
(`lidarHdFiles`: `IGNF_NUAGES-DE-POINTS-LIDAR-HD-produit` at zoom 12, its cells; read by the decoding workers' point
cloud module, natively by the same code),
colored by class, Eye-Dome Lighting on; the options given win. Over the whole country from higher up, its
surface model shaded (a WMTS of the Géoplateforme, made from the same survey) stands in for the points: see the
example [LiDAR HD over France](../examples/lidar-hd).

`LIDAR_HD_FOOTPRINTS` shows where the survey is, as cartes.gouv.fr does: its survey blocks (`blocks`, outlined,
filled over the whole country) and its tiles of a square kilometre (`tiles`, outlined from zoom 11), a style each:

```ts
map.vectorTiles({ style: LIDAR_HD_FOOTPRINTS.blocks, attribution: IGN_ATTRIBUTION }).vectors();
map.vectorTiles({ style: LIDAR_HD_FOOTPRINTS.tiles, attribution: IGN_ATTRIBUTION }).vectors();
```

## A virtual point cloud

A Virtual Point Cloud (`.vpc`, as PDAL wrench and QGIS write it) lists the COPC files of a survey: a STAC
ItemCollection, a feature for each file with its box (degrees) and its file (the asset `data`, its URL relative to the
VPC's). Its URL as the layer's: the engine reads it once, its files the children of the tree's root, and opens those in
view as `files` does; `vpcFiles` gives the layer's options with those `files`, from its URL or from the VPC itself
(read elsewhere, made in the page), the options given added:

```ts
map.addPointCloud({ url: 'survey.vpc', colorBy: 'classification', edl: true });
map.addPointCloud(vpcFiles(await (await fetch('survey.vpc')).json(), { colorBy: 'classification' }));
```

See the example [a virtual point cloud](../examples/vpc).

Point clouds are decoded in the decoding workers (see [3D Tiles](./tiles3d#decoding-and-heights)), the LAZ
decoder (`isard_points_bg.wasm`) loaded with the first chunk.

## CRS and heights

The positions are reprojected as they are decoded: the CRS of the file comes from its WKT (or a Potree's proj4
definition, an EPT's EPSG name), read by the engine (`isard_geodesy::file_crs`, the browser's and the native engine's), its
EPSG code naming a built-in CRS (Lambert-93, the CC zones, UTM: see [projections](../guide/projections)) or one
registered with `registerCrs`; `crs` gives another (`proj4('EPSG:2992')`, or any object with `forward` and `inverse`).
Natively the same: the CRS built in, the application's own only when it is not (`add_point_cloud`'s `resolve`). The
page's CRS is called on a grid of each node (9 × 9 positions at most, one every 125 m), every point interpolated in it, in the
workers: within a millimetre of the exact position (tested in `crates/domain/layers/src/lidar/frame.rs`).

Heights: the engine's are ellipsoidal (those of 3D Tiles, and of the IGN's relief raised by the geoid). The engine reads
from the file whether its altitudes are above the French geoid (Lambert-93, the CC zones, a WKT naming IGN69, NGF or an
overseas height: Réunion 1989, Guadeloupe 1988…; not where its vertical CRS is above the ellipsoid) and the metres of a unit of z (its vertical unit, a US survey foot…);
`geoid` and `verticalScale` say otherwise. Those altitudes are raised by the height of the place's geoid grid (RAF20 in
mainland France). `verticalOffset` adds metres to the altitudes where the cloud stands: a scan not georeferenced, its
floor above zero, set on the ground (`verticalOffset: -2.55` for a floor at 2.55 m); the camera then turns about it, not
about the ground under it. Its colors by altitude (`elevationRange`) and `pointCloudInfo`'s altitudes stay the file's.

## Style

| | |
|---|---|
| `colorBy` | `'rgb'` (the default for files with colors), `'classification'` (the default otherwise), `'elevation'`, `'intensity'` |
| `classifications` | `{ [code]: { color, visible } }` over the default classes: ASPRS, then LiDAR HD's 64 (permanent structures), 65 (artefacts, hidden), 66 (virtual points), 67 (miscellaneous buildings); the noise 7 and 18 hidden. A new value replaces the one before whole; to change a class and keep the others: `{ ...lidar.getStyle().classifications, 6: { visible: false } }` |
| `elevationRange`, `elevationRamp` | altitudes (metres, the file's datum) mapped onto the ramp; the file's by default |
| `intensityRange` | intensities mapped from black to white; the bulk of the first node's by default |
| `pointSize`, `maxPointSize` | CSS pixels (2, 4) |
| `sizeMode` | `'adaptive'` (the spacing of the finest level drawn there, at the point's distance, between the two sizes) or `'fixed'` |
| `shape` | `'circle'` or `'square'` |
| `edl` | Eye-Dome Lighting: each point shaded by the depth of its neighbours on screen, the relief of a cloud without colors or normals read at once; `true`, or `{ strength, radius }`. `strength` is 1 by default; it is on Potree's scale, whose viewer starts at 0.4 |
| `maxScreenSpaceError`, `pointBudget` | see [loading](#loading) |

The engine reads the style (`isard_layers::lidar::style::PointCloudStyle`): a malformed one (a color that is not a
CSS color, an unknown `colorBy`) throws at `addPointCloud` or `setStyle`.

Points are drawn with depth: the relief and the buildings hide them, they hide what is behind them. With EDL they are
drawn into a framebuffer of their own, then laid over the frame with their depth.

## Picking

`pickFeature` (and `'hoverfeature'`) gives the point under the cursor of a COPC cloud: a GeoJSON Point at its
longitude, latitude and ellipsoidal height, its properties `classification`, `intensity`, `altitude` (in the file's
datum), `returnNumber`, `numberOfReturns`, `rgb`. Its attributes are read back from the GPU: nothing more is kept in
memory for it. The layer's `featureAt(hit.index, hit.node)` gives the same feature again (a point's index is in its
node).

<LiveExample slug="pointcloud" height="520px" />

## EPT

An EPT (Entwine Point Tile, the USGS's 3DEP LiDAR among others) is read by its `ept.json`: `addPointCloud({ url:
'…/ept.json' })`. Its octree is the same as COPC's, traversed by the same budget and error: its hierarchy files
(`ept-hierarchy/`) loaded as the traversal reaches them, each node's LAZ file (`ept-data/`, LAS 1.0 to 1.4, point
formats 0 to 3 or 6 to 8) decoded in the workers. Its CRS from its `srs` (the WKT, else its EPSG code), colored by
RGB when its schema has them. Nodes in another format than LAZ (`binary`, `zstandard`) are not read.

<LiveExample slug="pointcloud-ept" height="480px" />

## Potree

A Potree 2.0 cloud (PotreeConverter 2's output) is read by its `metadata.json`: `addPointCloud({ url:
'…/metadata.json' })`, its `hierarchy.bin` and `octree.bin` beside it read by ranges, as a COPC file is. Its hierarchy's
chunks loaded as the traversal reaches them, each node's points decoded in the workers: interleaved (`DEFAULT`), or
attribute after attribute, its positions and colors as Morton codes, compressed by Brotli (`BROTLI`: decoded by the
Potree module, loaded with the first such node). Its CRS from its `projection` (a proj4 string: Lambert-93, the UTM
zones, `+init=epsg:`), else `crs`; a cloud in local metres gets a CRS of its own, as the example stands iTowns' lion
in the Tuileries: `crs: transverseMercator({ lon0, k0: 1, x0: 0, y0: -northing })`.

<LiveExample slug="pointcloud-potree" height="480px" />

A Potree 1.x cloud (PotreeConverter 1.4 to 1.8) is read by its `cloud.js`: `addPointCloud({ url: '…/cloud.js' })`,
as an EPT is: its hierarchy files (`r….hrc`, every `hierarchyStepSize` levels) loaded as the traversal reaches them,
each node's file in the octree's folder (`octreeDir`) decoded in the workers: interleaved records (`r….bin`: positions
from the node's corner, `COLOR_PACKED`, `INTENSITY`, `CLASSIFICATION`, returns) or a LAS or LAZ file each. Its CRS from
its `projection` when it gives one, else `crs` (often empty: `crs: 'EPSG:32755'` for a cloud in UTM 55 S).

```ts
map.addPointCloud({
  url: 'https://raw.githubusercontent.com/masonproco/melbournePotree/f1a32efa243bd3c7a61f975e3c1155078ecf73d5/pointcloud/cloud.js',
  crs: 'EPSG:32755',
});
```
