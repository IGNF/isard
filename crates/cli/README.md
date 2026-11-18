# isard-cli

> **Data prepared before the map, by the computations the map runs.** A native command line on
> [`isard-geodesy`](../geodesy/): what the map does on the fly to the data it is given (reprojecting it, raising its
> altitudes by the geoid, turning panoramas by the meridians' convergence), done once to a file, with the same numbers.

```sh
cargo run --release -p isard-cli -- reproject parcels.geojson parcels-wgs84.geojson
```

`cargo install --path crates/cli` puts the `isard` binary on the PATH; `isard help` lists the commands:

| Command | What it does |
|---|---|
| `isard reproject <in> <out> [--from <crs>] [--to <crs>]` | GeoJSON (its `crs` member) or a GeoTIFF (its GeoKeys) from its CRS to another built-in one, by default longitudes and latitudes. A GeoTIFF is resampled bilinearly (`--nearest` for classes), as many pixels along its diagonal (`--resolution` sets their size) |
| `isard heights <in> <out> --to ellipsoidal\|altitude [--crs <crs>]` | altitudes (NGF-IGN69, the overseas networks) to heights above the ellipsoid and back by the IGN's geoid grids: a GeoJSON's third coordinates, a GeoTIFF's heights |
| `isard attitudes <in> <out> [--crs <crs>] [--geoid on\|off]` | a vehicle's panoramas (the orientations file of `loadPanoramas`: positions and heading, pitch, roll in a projected CRS's grid) to longitudes and latitudes, attitudes against the true north and heights above the ellipsoid; the map then turns and raises nothing |
| `isard proj-check [--fixture <file>] [--geoid-fixture <file>] [--write]` | the reference points of the projections (`tests/fixtures/crs.json`) and of the geoid (`tests/fixtures/geoid.json`) made again with PROJ (`projinfo`, `proj` and `cct` on the PATH) and compared with the files and with isard: the acceptance test of [changing the geodesy](../../docs/contribute/geodesy.md) |

The CRSs are those built in (`isard_geodesy::crs`): EPSG:4326, EPSG:3857, Lambert-93, the CC zones, the UTM zones,
the overseas territories' grids, the polar grids. Another CRS (Lambert II étendu on NTF, a national grid) goes through
GDAL or PROJ first.

GeoTIFF is read and written in pure Rust (the `tiff` crate, LZW and Deflate): one image of 8 or 16-bit unsigned, 16 or
32-bit signed or 32 and 64-bit float samples, interleaved, georeferenced by its pixel scale and a tie point (no
rotation), in an EPSG CRS. JPEG-compressed images and bands in separate planes are not read; GDAL's `gdal_translate`
turns them into one that is. The output is Deflate-compressed, its no-data value in GDAL's tag.

Built and run in the checks (`bun run test:cli`); its tests in `src/**/tests.rs` (`cargo test -p isard-cli`).
