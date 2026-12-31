# Changing the geodesy

For a geodesist, a geodesy team or a company maintaining isard's projections and geoid without knowing the engine.
Everything isard computes about the Earth's shape lives in one place, `crates/domain/geodesy` (Rust, no GPU, no browser), and
is checked against [PROJ](https://proj.org) by one command. Change it there, run the command, and every part of isard
follows.

## What is there

| | Files |
|---|---|
| The ellipsoids, ECEF and east-north-up frames | `crates/domain/geodesy/src/body.rs` |
| The projections (Lambert conformal conic, polar stereographic, transverse Mercator) on any ellipsoid, their meridians' convergence and scale factor | `crates/domain/geodesy/src/projection/` (`conic.rs`, `transverse.rs`, `ellipsoid.rs`) |
| The CRSs built in, by EPSG code or name | `crates/domain/geodesy/src/crs.rs` |
| UTM and MGRS: zones, latitude bands, 100 km squares, a position written and read | `crates/domain/geodesy/src/mgrs.rs` |
| The CRS a file says it is in, and a `.prj`'s CRS (WKT read into a projection) | `crates/domain/geodesy/src/file_crs.rs`, `wkt.rs` |
| The geoid grids | `crates/domain/geodesy/data/geoid/grids.json` (the manifest) and `<name>.bin` (the nodes), read by `geoid.rs` |
| A vehicle's attitude turned to true north | `crates/domain/geodesy/src/orientation.rs` |

## Who uses it

One implementation, three users: a change reaches all of them, with the same numbers.

- **The engine** (the map, in the page's WebAssembly and natively): its flat views in Lambert-93, the CC zones, UTM and the polar grids, the
  relief, 3D Tiles and point clouds raised by the geoid.
- **The SDK** (`packages/typescript`): its CRSs (`getCrs`, `registerCrs`, `reproject`, `gridNorth`, the rasters and
  vector tiles in another grid, the data files read) are a thin facade over the crate's WebAssembly module, generated
  from `bindings/geodesy` (`generated/geodesy/geodesy.ts` over `geodesy/module.ts`): the class `Crs`, the names'
  registry (`isard_geodesy::crs::Registry`, held by the module), a proj4 definition read by `isard_geodesy::proj4` in
  the texts module (`bindings/geodesy-texts`, compiled at its first use) into its parameters (`CrsParameters`), which
  the geodesy module takes: it reads no text. Only an object an application plugs in (proj4js's `proj4('EPSG:27572')`)
  is computed elsewhere: it stays on the page, a point at a time, its grid north from its own conversions
  (`isard_geodesy::crs::grid_north_of`).
- **The command line** (`isard`): data prepared before the map ([data prepared before the map](../guide/prepare)).

## The acceptance test

```sh
cargo run --release -p isard-tools -- proj-check
```

It runs PROJ (`projinfo`, `proj` and `cct` on the PATH, its grids in PROJ's data) on two files of reference points
and compares, with the files and with isard:

- `tests/fixtures/crs.json`: 77 points in 33 CRSs, each with PROJ's easting, northing, meridians' convergence and scale
  factor. isard must stay within **1 mm** forward and back, **1e-6°** of convergence and **1e-7** of scale (today:
  under a micrometre, 5e-9°, 5e-9).
- `tests/fixtures/geoid.json`: points in each grid's territory with PROJ's geoid height there. isard must stay within
  the grid's `within` (the error of the nodes it keeps, in the manifest) and a centimetre.

The same files are read by `cargo test` (the crate's acceptance tests, `crates/domain/geodesy/tests/proj.rs`, and the camera's
flat views, `crates/domain/map/tests/proj.rs`) and by `bun test` (the SDK's CRSs and `gridNorth`): the checks of every pull
request fail when a number moves past its tolerance.

Three more files were made with PROJ, when MGRS, the `.prj` reading and the proj4 reading moved to the crate, and are
read the same way (`crates/domain/geodesy/tests/{mgrs,wkt,proj4}.rs`, the SDK's `test/geodesy/contracts.test.ts`):

- `tests/fixtures/wkt.json`: each CRS's WKT as `projinfo` writes it (GDAL's WKT1, ESRI's, WKT2, with and without its
  codes), what isard reads of it, and a point PROJ places with its projection: a projection isard makes from the WKT's
  parameters must place it within **1 mm**.
- `tests/fixtures/proj4.json` (`bun scripts/test/proj4-fixture.ts`): proj4 definitions (the built-in CRSs', others
  as `projinfo` writes them, some as applications write them), whether isard reads each, the built-in code one read
  is, and its points as `proj` places them: within **1 mm**, **1e-6°** of convergence and **1e-7** of scale.
- `tests/fixtures/mgrs.json`: positions' UTM easting and northing from `proj` (isard within 1 mm) and their MGRS texts.

## Changing a projection

1. Change `crates/domain/geodesy/src/projection/`. A new CRS built in: its EPSG code in `Conic::from_epsg` or
   `Transverse::from_epsg` (and a point or more in `tests/fixtures/crs.json`: its code, a `place`, its `lon` and `lat`).
2. `cargo run --release -p isard-tools -- proj-check --write`: the points' PROJ values written again, isard compared.
3. `cargo test -p isard-geodesy`, then `bun run build && bun run test`: the engine and the SDK follow.

## Adding a projection method

A CRS of a method isard has (Lambert conic, polar stereographic, transverse Mercator) stays in the crate, as above. A new
method (an oblique Mercator, or the azimuthal equal-area of EPSG:3035) does not: every projection isard reads can also be the plane of a
flat view, so the camera and the shaders must place points in it. Plan it with someone who knows the engine.

In the geodesy, by a geodesist:

1. the method in `crates/domain/geodesy/src/projection/`, a file of its own, and its variant of `Projection`
   (`crates/domain/geodesy/src/projection.rs`), with its convergence and scale factor;
2. what names it: `crs.rs` if a CRS is built in, `file_crs.rs` (`Method`), `proj4.rs`, `bindings/geodesy` and
   `bindings/geodesy-texts` (the method's number between the two modules);
3. its points in `tests/fixtures/crs.json`, `wkt.json` and `proj4.json`.

In the engine:

1. `crates/domain/map/src/camera/plane.rs` (`min_zoom`, `reaches`, `PlaneFrame`) and a file beside `camera/conic.rs` and
   `camera/transverse.rs` for its terms round the view's center;
2. `crates/domain/map/src/camera/uniforms.rs`, which gives them to the GPU;
3. `project_up` in `crates/technique/graphic-engine/src/shaders/shared/view.wgsl`, which tells the methods apart by a number
   (`view.plane[1].z`).

The flat views and `convergence_and_scale` take one scale factor at a point, which only a conformal projection has. An
equal-area one, as EPSG:3035's, asks for more than these steps: decide first how it is drawn.

The compiler stops on each exhaustive `match` of `Projection`. It does not see two of the places: a proj4 name not added
is refused as an unknown method, and the number in `view.wgsl` is compared by hand, so draw a flat view in the new
projection before merging.

## Adding or replacing a geoid grid

No code: data, the manifest and the acceptance test.

1. Add the grid to `crates/domain/geodesy/data/geoid/grids.json`: its `name` (its file, lowercase), `territory`, `proj`
   (the PROJ grid, `fr_ign_*.tif`), `datum` (the altitudes it lifts), `verticalCode` and `verticalName` (their vertical
   CRS in the EPSG registry: a file naming it is lifted), `every` (one node in so many kept: the fewest within about 0.1
   m) and `layer` (`base` for a territory, `island` for an island laid over one). The base grids first: the first a
   place is in wins.
2. `bun scripts/dev/geoid.ts`: each grid's nodes read through PROJ, written to `<name>.bin`, and its geometry and `within`
   written into the manifest.
3. A reference point in its territory in `tests/fixtures/geoid.json` (`grid`, `place`, `lon`, `lat`), then
   `cargo run --release -p isard-tools -- proj-check --write`: its height from PROJ, isard compared.

A manifest that does not hold fails the build (`cargo build`), saying which grid and which field (`build.rs`, its
rules in `src/geoid/manifest.rs`): a step not positive, a size its file disagrees with, a grid named twice. Beyond a
grid its edge value holds over `margin` degrees then fades to 0 over `fade` (the manifest's), so that the surface has
no step anywhere.

## What must stay true

- The tolerances above, on every reference point.
- The projections conformal and continuous over their zones: the engine sums a transverse Mercator's power series round
  the view's center from them, and the GPU draws in 32-bit floats from there.
- The geoid continuous everywhere (`continuous_everywhere` in `src/geoid.rs`'s tests).
- No GPU, no browser, no I/O in the crate: `bun run lint` checks it ([the dependency rule](../architecture#the-pattern)).
- Its WebAssembly module within its size budget (`isard_geodesy` in `scripts/build/modules.ts`): it is embedded in the SDK.
- No slower than before: every reprojected point goes through `forward` or `inverse`. On WebAssembly, libm's `hypot`
  (and so `f64::asinh`) costs some ten sines and `f64::sin_cos` two reductions of the angle: the projections take
  `hypot`, `asinh` and `sin_cos` of `projection/ellipsoid.rs` instead, a series by Clenshaw's recurrence. Measured by
  `cargo bench -p isard-layers --bench reprojection` and `bun run perf features --crs=2154` against `main`.
