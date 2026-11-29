# isard-geodesy

> **The domain computations, once.** The bodies' ellipsoids, the French geoid, the built-in projections, the
> meridians' convergence: pure Rust, no GPU, no browser, no I/O. The engine runs them in the map, the SDK through
> their WebAssembly module, the [command line](../../../legacy/crates/tools/) before the map, so that a file prepared once and the same file
> reprojected on the fly give the same numbers.

```mermaid
flowchart LR
  geodesy["isard-geodesy<br/>ellipsoids · geoid · projections · convergence"]
  geodesy --> view["the map's camera<br/>its flat views, the relief raised"]
  geodesy --> placed["the 3D Tiles and point clouds<br/>placed on the body, lifted by the geoid"]
  geodesy --> cli["the command line<br/>data prepared before the map"]
  geodesy --> sdk["isard_geodesy_bg.wasm (bindings/geodesy)<br/>the SDK's built-in CRSs"]
```

```sh
cargo test -p isard-geodesy     # the unit tests, and PROJ's reference points (tests/proj.rs)
```

| Module | |
|---|---|
| `body` | the bodies (WGS 84, the Moon, Mars): longitude, latitude and height to body-centered coordinates (ECEF, the frame of 3D Tiles) and back, the local east-north-up axes |
| `geoid` | the IGN's geoid grids over mainland France (RAF20) and overseas: altitudes to heights above the ellipsoid (`data/geoid/`, made by `scripts/dev/geoid.ts`) |
| `projection` | Lambert-93, the CC zones and the polar stereographic grids (`Conic`), the UTM zones and the overseas territories' grids (`Transverse`, Krüger's series), forward and inverse, with the meridians' convergence and the scale factor (`convergence_and_scale`) |
| `crs` | the CRSs built in by EPSG code or name (`epsg_code`, as `data/crs.ts`'s `epsgCode`): longitudes and latitudes, Web Mercator and the projections; the EPSG area of use of those that have one (`area_of_use`, Lambert-93 so far) |
| `file_crs` | the CRS a file says it is in (its WKT, a proj4 definition, an EPSG name: `read`), and whether its altitudes are above the geoid by default (`geoid_by_default`) |
| `orientation` | a vehicle's attitude (heading, pitch, roll as iTowns reads them), turned from a grid's north to the true north |

## Checked against PROJ

`tests/fixtures/crs.json` holds 77 points in 33 of the CRSs built in, computed with PROJ: easting, northing, the
meridians' convergence and the scale factor. `tests/proj.rs` reads it (forward and back within a millimetre,
1e-6° of convergence, 1e-7 of scale), the SDK's `bun test` of `data/crs.ts` and of `gridNorth` too.
`tests/fixtures/geoid.json` holds a point or more of each geoid grid with PROJ's height (`tests/proj.rs` too).
`cargo run -p isard-tools -- proj-check` makes both again with PROJ and compares; `--write` writes the files again.

## In the SDK

The SDK's built-in CRSs (`packages/typescript/src/geodesy/crs.ts`) are a facade over this crate's WebAssembly module
(`isard_geodesy_bg.wasm`, built by the crate `isard-bindings-geodesy` in `bindings/geodesy`): embedded in the package and compiled at its import, its
calls synchronous, arrays of points converted in one call. `bun run build` makes it.

## The geoid's grids

`data/geoid/grids.json` describes them (territory, PROJ grid, datum, layer, geometry); `build.rs` reads it when the
crate is built and embeds each `<name>.bin`. A grid is added or replaced without code: the manifest, `bun
scripts/dev/geoid.ts`, a reference point in `tests/fixtures/geoid.json` and `isard proj-check --write`
([changing the geodesy](../../../docs/contribute/geodesy.md)).

## Its place, and why

- **A crate of its own, at the centre.** Geodesy is owned by its own trade: a geodesy team changes the geoid or a
  projection here without knowing the engine or the page, and every other crate, the SDK and the command line take the
  same numbers from it. It depends on no other isard crate.
- **Pure: no GPU, no browser, no I/O.** No wasm-bindgen (`scripts/lint/dependency-rule.ts`): its JavaScript boundary is
  `bindings/geodesy`, and the same code runs in the map, in the SDK and natively.
- **Tested against an external reference.** The acceptance tests in `tests/` go through the public API only and compare
  with PROJ, the reference a geodesist trusts; the unit tests inline at the end of each module (`mod tests`) see its
  private items. The grids are the crate's own data, in `data/` (`scripts/lint/crate-layout.ts` keeps data out of `src/`),
  the reference points the repository's, shared with the SDK's tests (`tests/fixtures/`).

The trades and the rules for the whole repository: [where the domain code lives](../../../docs/contribute/domain.md).
