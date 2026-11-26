# isard-weather

> **The fields of a weather or ocean model, read from their files into grids** of longitudes and latitudes: GRIB2
> messages and classic NetCDF files. Also the wind through a city's streets, and the particles the flow layers throw
> into a field of velocities. No GPU, no I/O.

```mermaid
flowchart LR
  file["GRIB2 or NetCDF file"] --> read["isard_weather::read"]
  read --> grib["grib<br/>templates 5.0 · 5.2 · 5.3"]
  read --> netcdf["netcdf<br/>CDF-1 · CDF-2 · CDF-5, CF"]
  grib --> ccsds["ccsds<br/>template 5.42"]
  grib --> grids
  netcdf --> grids["grids<br/>north → south rows,<br/>west → east columns,<br/>NaN where no value"]
  grids --> flow["flow layers<br/>(wind, currents)"]
```

```sh
cargo test -p isard-weather     # the unit tests, against what ecCodes reads (data/); tests/: the Wind example's file
```

The test data in `data/` are NOAA's GFS over western Europe packed three ways, AROME packed with CCSDS and a CF
NetCDF file; `tests/example.rs` reads the Wind example's global GFS file (`examples/wind/`) through the public API.

## What it reads

| Module | |
|---|---|
| `grib` | GRIB2 (edition 2) on a regular latitude/longitude grid (template 3.0, any scanning order), its values packed simply (5.0), in groups (5.2), in groups of spatial differences (5.3, NOAA's GFS) or with CCSDS (5.42), with or without a bitmap; the parameter's short name, CF standard name and units for the usual ones, its level and the time it is valid at |
| `ccsds` | the CCSDS lossless decompression (CCSDS 121.0-B, as libaec codes it) of template 5.42: Météo-France's AROME, ECMWF's open data |
| `netcdf` | NetCDF-3 (CDF-1, CDF-2, CDF-5), its variables over latitude and longitude read with the CF conventions (`scale_factor`, `add_offset`, `_FillValue`, `missing_value`, a time "since" a date), one grid for each time and level |
| `time` | dates and CF times to milliseconds since 1970 |
| `street` | the wind through a city's streets: the buildings' footprints on a grid of cells, the flow round them (`streetWind`) |
| `flow` | the particles of the flow layers (wind, currents) carried by a field of velocities: what the engine's flow layer uploads each step |
| `module` (feature `module`) | the grid module (`isard_grid_bg.wasm`): `readGrids` for the basemap workers |

Every grid comes the same way: rows from north to south, columns from west to east, its corners' longitudes and
latitudes, not a number where there is no value.

The crate does not read GRIB2 packed with JPEG 2000 or PNG, nor NetCDF-4 (HDF5).

## As a module

With its `module` feature, the crate is the grid module, loaded by the basemap workers with the first file
`map.readGrids` reads. `scripts/build/build.ts` builds it, and `scripts/build/size.ts` budgets its gzipped size.

Fuzzed in [`fuzz/`](../../../fuzz/README.md): `grid`.

## Its place, and why

- **A crate of its own** because its readers are a WebAssembly module of their own (`isard_grid_bg.wasm`), loaded by
  the basemap workers with the first grid only. It was `isard-grid` until #526, named now as the trade that owns it;
  the module keeps its name. The particles (`flow`) came from `isard-core`: the weather is their only user, and the
  module, which does not export them, does not grow by them.
- **What it uses.** `isard-core` (the camera the particles are thrown in), for `flow` only; the readers use no other
  crate.
- **Pure: no GPU, no browser, no I/O.** wasm-bindgen and js-sys only behind the `module` feature
  (`scripts/lint/dependency-rule.ts`).
- **Cargo's layout.** `src/`: the code, each module's unit tests inline at its end; `tests/`: the tests through
  the public API on files from outside the crate; `data/`: the crate's test files, the fuzzer's seeds too.

The trades and the rules for the whole repository: [where the domain code lives](../../../docs/contribute/domain.md).
