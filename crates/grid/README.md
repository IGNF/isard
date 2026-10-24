# isard-grid

The fields of a weather or ocean model read from their files into grids of longitudes and latitudes: GRIB2 messages
and classic NetCDF files. No WebGL, no I/O: tested natively against what ecCodes reads (`tests/data/`: NOAA's GFS over
western Europe packed three ways, a CF NetCDF file, and the Wind example's global GFS file).

- `grib`: GRIB2 (edition 2) on a regular latitude/longitude grid (template 3.0, any scanning order), its values packed
  simply (5.0), in groups (5.2) or in groups of spatial differences of order 1 or 2 (5.3, NOAA's GFS), with or without a
  bitmap; the parameter's short name, CF standard name and units for the usual ones (wind, temperature, pressure…),
  its level and the time it is valid at.
- `ccsds`: the CCSDS lossless decompression (CCSDS 121.0-B, as libaec codes it) of GRIB2's data template 5.42.
- `netcdf`: NetCDF-3 (CDF-1, CDF-2, CDF-5), its variables over latitude and longitude read with the CF conventions
  (`scale_factor`, `add_offset`, `_FillValue`, `missing_value`, a time "since" a date), one grid for each time and
  level.
- `time`: dates and CF times to milliseconds since 1970.

Every grid comes the same way: rows from north to south, columns from west to east, its corners' longitudes and
latitudes, not a number where there is no value. GRIB2 packed with CCSDS (5.42, Météo-France's AROME and ECMWF's open
data) is read by `ccsds`; JPEG 2000 or PNG packed GRIB2 and NetCDF-4 (HDF5) are not read.

With its `module` feature it is the grid module (`isard_grid_bg.wasm`): `readGrids` for the basemap workers, loaded
with the first file `map.readGrids` reads. Built by `scripts/build.ts`, its gzipped size budgeted in `scripts/size.ts`.
