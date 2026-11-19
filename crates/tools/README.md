# isard-tools

> **Data prepared before the map, by the computations the map runs.** A native command line on
> [`isard-geodesy`](../geodesy/): what the map does on the fly to the data it is given (reprojecting it, raising its
> altitudes by the geoid, turning panoramas by the meridians' convergence), done once to a file, with the same numbers;
> and the splats of a capture cut into 3D Tiles.

```sh
cargo run --release -p isard-tools -- reproject parcels.geojson parcels-wgs84.geojson
```

`cargo install --path crates/tools` puts the `isard` binary on the PATH; `isard help` lists the commands:

| Command | What it does |
|---|---|
| `isard reproject <in> <out> [--from <crs>] [--to <crs>]` | GeoJSON (its `crs` member) or a GeoTIFF (its GeoKeys) from its CRS to another built-in one, by default longitudes and latitudes. A GeoTIFF is resampled bilinearly (`--nearest` for classes), as many pixels along its diagonal (`--resolution` sets their size) |
| `isard heights <in> <out> --to ellipsoidal\|altitude [--crs <crs>]` | altitudes (NGF-IGN69, the overseas networks) to heights above the ellipsoid and back by the IGN's geoid grids: a GeoJSON's third coordinates, a GeoTIFF's heights |
| `isard attitudes <in> <out> [--crs <crs>] [--geoid on\|off]` | a vehicle's panoramas (the orientations file of `loadPanoramas`: positions and heading, pitch, roll in a projected CRS's grid) to longitudes and latitudes, attitudes against the true north and heights above the ellipsoid; the map then turns and raises nothing |
| `isard splat-tiles <scene.sog> <out/> --position <lon,lat,height> [--heading <deg>] [--scale <m>] [--up y\|-y\|z] [--leaf <n>]` | a file of Gaussian splats (SOG) cut into 3D Tiles 1.1 with levels of detail, each tile a glb of `KHR_gaussian_splatting` in SPZ (`bun run splats:tiles`), read and checked with [`isard-tiles3d`](../tiles3d/)'s decoders |
| `isard proj-check [--fixture <file>] [--geoid-fixture <file>] [--write]` | the reference points of the projections (`tests/fixtures/crs.json`) and of the geoid (`tests/fixtures/geoid.json`) made again with PROJ (`projinfo`, `proj` and `cct` on the PATH) and compared with the files and with isard: the acceptance test of [changing the geodesy](../../docs/contribute/geodesy.md) |

The CRSs are those built in (`isard_geodesy::crs`): EPSG:4326, EPSG:3857, Lambert-93, the CC zones, the UTM zones,
the overseas territories' grids, the polar grids. Another CRS (Lambert II étendu on NTF, a national grid) goes through
GDAL or PROJ first.

GeoTIFF is read and written in pure Rust (the `tiff` crate, LZW and Deflate): one image of 8 or 16-bit unsigned, 16 or
32-bit signed or 32 and 64-bit float samples, interleaved, georeferenced by its pixel scale and a tie point (no
rotation), in an EPSG CRS. JPEG-compressed images and bands in separate planes are not read; GDAL's `gdal_translate`
turns them into one that is. The output is Deflate-compressed, its no-data value in GDAL's tag.

## Its place, and why

- **The layer of the command line**, apart from the map: native, with files in and out, the one crate that does I/O.
  It was `isard-cli` until #526, named now for what it holds, the tools that prepare data; the command
  is still `isard`.
- **What it uses.** [`isard-geodesy`](../geodesy/): the numbers it writes are those the map computes; and
  [`isard-tiles3d`](../tiles3d/) for `splat-tiles`, which writes tiles its decoders read back (the command was a binary
  of that crate, behind a feature, until #526: the tools of every trade in one command line). Nothing depends on it.
- **Cargo's layout.** `src/`: one module per command, its unit tests in `<module>/tests.rs` (on sample points written
  in them: the whole reference files are the geodesy crate's acceptance tests).
- **Tested** by `cargo test -p isard-tools`, and built and run on a GeoTIFF in the checks (`bun run test:tools`).

The trades and the rules for the whole repository: [where the domain code lives](../../docs/contribute/domain.md).
