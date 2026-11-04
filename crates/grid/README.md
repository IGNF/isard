# isard-grid

> **The fields of a weather or ocean model, read from their files into grids** of longitudes and latitudes: GRIB2
> messages and classic NetCDF files. Also the wind through a city's streets. No GPU, no I/O.

```mermaid
flowchart LR
  file["GRIB2 or NetCDF file"] --> read["grid::read"]
  read --> grib["grib<br/>templates 5.0 · 5.2 · 5.3"]
  read --> netcdf["netcdf<br/>CDF-1 · CDF-2 · CDF-5, CF"]
  grib --> ccsds["ccsds<br/>template 5.42"]
  grib --> grids
  netcdf --> grids["grids<br/>north → south rows,<br/>west → east columns,<br/>NaN where no value"]
  grids --> flow["flow layers<br/>(wind, currents)"]
```

```sh
cargo test -p isard-grid     # against what ecCodes reads (tests/data)
```

The test data in `tests/data/` are NOAA's GFS over western Europe packed three ways, a CF NetCDF file, and the Wind
example's global GFS file.

## What it reads

| Module | |
|---|---|
| `grib` | GRIB2 (edition 2) on a regular latitude/longitude grid (template 3.0, any scanning order), its values packed simply (5.0), in groups (5.2), in groups of spatial differences (5.3, NOAA's GFS) or with CCSDS (5.42), with or without a bitmap; the parameter's short name, CF standard name and units for the usual ones, its level and the time it is valid at |
| `ccsds` | the CCSDS lossless decompression (CCSDS 121.0-B, as libaec codes it) of template 5.42: Météo-France's AROME, ECMWF's open data |
| `netcdf` | NetCDF-3 (CDF-1, CDF-2, CDF-5), its variables over latitude and longitude read with the CF conventions (`scale_factor`, `add_offset`, `_FillValue`, `missing_value`, a time "since" a date), one grid for each time and level |
| `time` | dates and CF times to milliseconds since 1970 |
| `street` | the wind through a city's streets: the buildings' footprints on a grid of cells, the flow round them (`streetWind`) |
| `module` (feature `module`) | the grid module (`isard_grid_bg.wasm`): `readGrids` for the basemap workers |

Every grid comes the same way: rows from north to south, columns from west to east, its corners' longitudes and
latitudes, not a number where there is no value.

The crate does not read GRIB2 packed with JPEG 2000 or PNG, nor NetCDF-4 (HDF5).

## As a module

With its `module` feature, the crate is the grid module, loaded by the basemap workers with the first file
`map.readGrids` reads. `scripts/build.ts` builds it, and `scripts/size.ts` budgets its gzipped size.

Fuzzed in [`fuzz/`](../../fuzz/README.md): `grid`.
