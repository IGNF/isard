# isard-tools

> **Data prepared before the map, by the computations the map runs.** A native command line on
> [`isard-geodesy`](../../crates/domain/geodesy/): what the map does on the fly to the data it is given (reprojecting it, raising its
> altitudes by the geoid, turning panoramas by the meridians' convergence), done once to a file, with the same numbers;
> the splats of a capture cut into 3D Tiles; and each crate played on its own, without the map nor a GPU.

```sh
cargo run --release -p isard-tools -- reproject parcels.geojson parcels-wgs84.geojson
```

`cargo install --path apps/tools` puts the `isard` binary on the PATH; `isard help` lists the commands. Without Rust,
`npx isard …` runs the same binary from the npm package `isard` (one package per platform, its optional dependencies:
`scripts/release/cli-packages.ts`):

| Command | What it does |
|---|---|
| `isard reproject <in> <out> [--from <crs>] [--to <crs>]` | GeoJSON (its `crs` member) or a GeoTIFF (its GeoKeys) from its CRS to another built-in one, by default longitudes and latitudes. A GeoTIFF is resampled bilinearly, coarser pixels averaging the source's under them (`--nearest` for classes), as many pixels along its diagonal (`--resolution` sets their size) |
| `isard heights <in> <out> --to ellipsoidal\|altitude [--crs <crs>]` | altitudes (NGF-IGN69, the overseas networks) to heights above the ellipsoid and back by the IGN's geoid grids: a GeoJSON's third coordinates, a GeoTIFF's heights |
| `isard attitudes <in> <out> [--crs <crs>] [--geoid on\|off]` | a vehicle's panoramas (the orientations file of `loadPanoramas`: positions and heading, pitch, roll in a projected CRS's grid) to longitudes and latitudes, attitudes against the true north and heights above the ellipsoid; the map then turns and raises nothing |
| `isard splat-tiles <scene.sog> <out/> --position <lon,lat,height> [--heading <deg>] [--scale <m>] [--up y\|-y\|z] [--leaf <n>]` | a file of Gaussian splats (SOG) cut into 3D Tiles 1.1 with levels of detail, each tile a glb of `KHR_gaussian_splatting` in SPZ (`bun run splats:tiles`), read and checked with [`isard-layers`](../../crates/domain/layers/)' decoders (`city::tiles3d`) |
| `isard assets <folder> --base <url> [--only ifc,fonts,styles] [--last-code <n>]` | the files isard loads from third-party hosts by default gathered into a folder for a [closed network](../../docs/guide/closed-network.md): web-ifc, the labels' fonts, the known vector styles (`isard_layers::maplibre_style::known_styles`) with their sprites and fonts, the styles rewritten to take them from the folder; fetched by the native host's network (`isard_system::native::Network`). Prints what to give the map |
| `isard inspect <file> [--page <file>] [--chunk <file>]` | a file read by the crate that owns its format, found by its first bytes, each part named by the function that read it: LAS, LAZ and COPC by [`isard-layers`](../../crates/domain/layers/src/lidar/) (header, VLRs, the CRS of its WKT, the COPC octree, points decoded to the GPU's vertices, their bounds and classes; a COPC file's head alone takes its hierarchy page and a chunk apart), GRIB2 and classic NetCDF by [`isard-layers`](../../crates/domain/layers/src/fields/) (each grid's name, level, time, size, corners, least, mean and largest values), a 3D tile (glb, b3dm, i3dm, pnts, cmpt) by [`isard-layers`](../../crates/domain/layers/src/city/tiles3d/) as the native engine decodes it (meshes, points, splats, images, features' properties, animations) |
| `isard tiles [--center <lon,lat>] [--zoom <z>] [--pitch <deg>] [--bearing <deg>] [--size <w>x<h>] [--globe]` | the tiles the camera chooses, by [`isard-map`](../../crates/domain/map/)'s camera and the tiles the ground drawn alone streams at 362 pixels, levels 0 to 20 (`isard_map::ground::tiles::GroundTiles`): how many at each level, the most wanted first, on the globe its blend with the plane |
| `isard draws [--center <lon,lat>] [--zoom <z>] [--pitch <deg>] [--bearing <deg>] [--size <w>x<h>] [--blocks <n>]` | the renderer's contract as text: a grid of buildings and circles prepared by [`isard-layers`](../../crates/domain/layers/) for the camera's frame into a GPU memory that only numbers its objects, then their draw lists (each draw's material, passes, spans, mesh and bindings) and the frame's passes walked from its graph (`isard_graphic_engine::renderer::frame::walk`): what wgpu or Metal draws from |
| `isard proj-check [--fixture <file>] [--geoid-fixture <file>] [--write]` | the reference points of the projections (`tests/fixtures/crs.json`) and of the geoid (`tests/fixtures/geoid.json`) made again with PROJ (`projinfo`, `proj` and `cct` on the PATH) and compared with the files and with isard: the acceptance test of [changing the geodesy](../../docs/contribute/geodesy.md) |

The CRSs are those built in (`isard_geodesy::crs`): EPSG:4326, EPSG:3857, Lambert-93, the CC zones, the UTM zones,
the overseas territories' grids, the polar grids. Another CRS (Lambert II étendu on NTF, a national grid) goes through
GDAL or PROJ first.

GeoTIFF is read and written in pure Rust (the `tiff` crate, LZW and Deflate): one image of 8 or 16-bit unsigned, 16 or
32-bit signed or 32 and 64-bit float samples, interleaved, georeferenced by its pixel scale and a tie point (no
rotation), in an EPSG CRS. JPEG-compressed images and bands in separate planes are not read; GDAL's `gdal_translate`
turns them into one that is. The output is Deflate-compressed, its no-data value in GDAL's tag, a BigTIFF past 4 GB of
samples. It is written with 1, 3 or 4 bands of 8 or 16-bit unsigned samples, 1 or 3 of 32-bit floats, 1 of the other
types; another count is refused before the output file is touched.

What `isard reproject` did not reach (the corners of a turned image) is marked as such: the alpha of a source that
declares one; without it, the source's no-data value; without either, NaN for floats, an alpha band added to three bands
of integers (declared as such in the file), for one band the end of its type that the image does not use, declared as
its no-data value. A pixel is left out when all its bands are no-data, as in `gdalwarp`; beside it, the pixels with data
weigh more. Of an image declared red, green, blue and other bands (an infrared), only the colors are read, which the
command says: `gdal_translate -b 4` gives the fourth apart.

## Its place, and why

- **The layer of the command line**, apart from the map: native, with files in and out, the one crate that does I/O, files and network: an application in `apps/` like `isard-native`, not a layer.
  It was `isard-cli` until #526, named now for what it holds, the tools that prepare data; the command
  is still `isard`.
- **What it uses.** [`isard-geodesy`](../../crates/domain/geodesy/): the numbers it writes are those the map computes; and
  [`isard-layers`](../../crates/domain/layers/) for `splat-tiles`, which writes tiles its decoders read back (the command
  is here so that the tools of every trade are in one command line). And to play each crate
  on its own (`inspect`, `tiles`, `draws`): `isard-layers` (its GRIB2 and NetCDF readers, `fields`; as
  the native engine decodes, features `draco` and `sog`), `isard-map`. Rather than an `examples/` folder per
  crate (Cargo's layout here holds none): one command line a newcomer runs on the repository's fixtures. Nothing depends
  on it.
- **Cargo's layout.** `src/`: one module per command, its unit tests inline at its end (on sample points written
  in them: the whole reference files are the geodesy crate's acceptance tests); `tests/`: the commands that play the
  crates run on the repository's fixtures.
- **Tested** by `cargo test -p isard-tools`, and built and run on a GeoTIFF in the checks (`bun run test:tools`).

```sh
cargo run -q -p isard-tools -- inspect crates/domain/layers/data/lidar/paris_header.bin \
  --page crates/domain/layers/data/lidar/paris_page.bin --chunk crates/domain/layers/data/lidar/paris_4-4-10-1.laz
cargo run -q -p isard-tools -- inspect examples/wind/gfs-wind-10m.grib2
cargo run -q -p isard-tools -- inspect crates/domain/layers/data/tiles3d/lille_L11_00.b3dm
cargo run -q -p isard-tools -- tiles --center 2.35,48.85 --zoom 15 --pitch 60
cargo run -q -p isard-tools -- tiles --zoom 6 --pitch 30 --globe
cargo run -q -p isard-tools -- draws --blocks 3
```

The trades and the rules for the whole repository: [where the domain code lives](../../docs/contribute/domain.md).
