# Data prepared before the map

The map takes data as it comes: GeoJSON in Lambert-93 reprojected as it loads, a relief in altitudes raised by the
geoid, a vehicle's panoramas turned by the meridians' convergence ([projections](./projections),
[the geoid](./basemaps#the-french-geoid), [panoramas](./streetview)). Data a team controls can be prepared once
instead, before the map, by a command line on the same computations (`crates/domain/geodesy`): the file the map then loads
needs no CRS, no geoid and no turn, and gives the numbers the map would have given.

```sh
cargo run --release -p isard-tools -- reproject parcels.geojson parcels-wgs84.geojson
```

`npx isard help` runs it from the npm package `isard`, without Rust (its binary for macOS, Linux with glibc or Windows,
installed with it), and lists the commands. From a clone of the repository, `cargo install --path apps/tools` puts the
`isard` binary on the PATH (Rust's toolchain, nothing else).

## Prepared, or on the fly

| The data | | Why |
|---|---|---|
| Yours: a survey, a vehicle's panoramas, a relief or an orthophoto you publish, a layer you serve as files | **prepared** | done once, not in every visitor's page; checked once (`proj-check`, the file opened in QGIS); the map loads longitudes and latitudes and ellipsoidal heights, its defaults |
| A point cloud (COPC, EPT, Potree) | **on the fly** | its points are reprojected as they are decoded, in the workers, within a millimetre ([CRS and heights](../layers/pointclouds#crs-and-heights)). A plain LAZ or LAS is made a COPC first (PDAL), so that only the nodes in view are downloaded |
| A service: WMTS, WMS, WFS, OGC API, the Géoplateforme | **on the fly** | its CRS is its own, its data changes: the map reprojects its tiles and features as they arrive ([rasters in another grid](./projections#rasters-in-another-grid), [GeoJSON in another CRS](./projections#geojson-in-another-crs)) |
| A file the user drops on the map, an API's answer | **on the fly** | it exists only in the page: the map reads its CRS (`crs` member, `.prj`) and reprojects it |

Both give the same numbers: the command line, the engine and the SDK's built-in CRSs run one implementation of the
projections and the geoid (`crates/domain/geodesy`), checked against the reference points of PROJ
(`tests/fixtures/crs.json`, `tests/fixtures/geoid.json`): within a micrometre and 1e-8° of convergence.

## The commands

### Reprojected

```sh
isard reproject parcels-l93.geojson parcels.geojson                 # from its `crs` member to longitudes and latitudes
isard reproject roads.geojson roads-cc49.geojson --from EPSG:2154 --to EPSG:3949
isard reproject ortho-l93.tif ortho-wgs84.tif                       # a GeoTIFF, from its GeoKeys
isard reproject classes.tif classes-utm.tif --to EPSG:32631 --nearest --resolution 10
```

GeoJSON: every position of its features and geometries, heights kept; in longitudes and latitudes without a `crs`
member (RFC 7946), else with its name; a stale `bbox` dropped. A GeoTIFF: each pixel of the new grid taken back to the
source, bilinearly (`--nearest` for classes), as many pixels along its diagonal as the source (`--resolution` sets
their size in the target's units), its no-data value kept (NaN or 0 where the source has none). It reads one image of
8 or 16-bit unsigned, 16 or 32-bit signed or 32 and 64-bit float samples, interleaved, georeferenced by a pixel scale and
a tie point in an EPSG CRS, uncompressed, LZW or Deflate (pure Rust, the `tiff` crate); not a JPEG-compressed one or
bands in planes (`gdal_translate -co COMPRESS=DEFLATE` first). The CRSs are [those built in](./projections#built-in-crss);
another one (on NTF, a national grid) goes through GDAL or PROJ.

### Heights

```sh
isard heights survey.geojson survey-h.geojson --to ellipsoidal      # NGF-IGN69 altitudes + the geoid's height
isard heights dem-h.tif dem.tif --to altitude                       # and back, on a GeoTIFF of heights
```

The IGN's geoid grids the map raises altitudes with ([the French geoid](./basemaps#the-french-geoid)), mainland and
overseas: a GeoJSON's third coordinates, or each pixel of a one-band GeoTIFF (signed or float; its no-data left alone),
at its center. Out of the grids, heights are left as they are.

### Panoramas

```sh
isard attitudes panoramicsMetaDataParis.geojson panoramas.geojson
```

The orientations file of `addPanoramas` (`orientationsUrl`: points in a projected CRS, the vehicle's `heading`, `pitch`
and `roll` in its grid) to longitudes and latitudes, the attitudes turned to the true north by the meridians'
convergence (the whole frame, its pitch and roll with it) and the altitudes raised to ellipsoidal heights (by default
in Lambert-93, as the map does; `--geoid on|off`). Its `crs` member names CRS84: the map then neither turns nor raises
it, and draws it as it draws the original (the rotations within 2e-7, the positions within a nanometre).

```ts
map.addPanoramas({ url, orientationsUrl: 'panoramas.geojson', calibrationUrl });
```

### The projections against PROJ

```sh
isard proj-check            # tests/fixtures/crs.json made again with PROJ (`proj`, `projinfo`), compared
isard proj-check --write    # and written again: a point added, PROJ updated
```

The reference points of the projections (77, in 33 of the built-in CRSs: their easting, northing, convergence and
scale) and of the geoid (a point or more of each grid) that `cargo test` and `bun test` read. The command says how far
isard is from PROJ (under a micrometre forward, 5e-9° of convergence; the geoid within its grids' error) and fails if
a point moved: the acceptance test of [changing the geodesy](../contribute/geodesy).
