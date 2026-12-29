//! Fields: the files of a weather or ocean model (a wind's components, a temperature) read into grids of longitudes
//! and latitudes (`isard_data::grids::Grid`).
//!
//! - `grib`: GRIB2 messages (edition 2) on a regular latitude/longitude grid (template 3.0), their values packed simply
//!   (5.0), in groups (5.2), in groups of spatial differences (5.3, NOAA's GFS) or with CCSDS (5.42, Météo-France's
//!   AROME, ECMWF's open data), with or without a bitmap
//! - `layer`: the flow layer, the particles of a field stepped in the map's view and their trails drawn, its fields
//!   read at its time (a model's hours)
//! - `step`: the flow and street wind layers of a map stepped in a frame
//! - `wind`: a velocity's fields paired from grids (`wind_fields`), the velocity at a place and a time (`wind_at`)
//! - `bytes`: how a task's input and output are written
//! - `task`: a model's file read into grids away from the page's thread
//! - `image`: fields from an image's pixels (the components in red and green)
//! - `street_wind`: the wind through a city's streets, a square of buildings read from vector tiles and solved
//!   (`isard_analysis::street_wind`) away from the page's thread
//! - `ccsds`: the CCSDS lossless decompression of GRIB2's data template 5.42 (libaec's algorithm)
//! - `netcdf`: classic NetCDF files (CDF-1, CDF-2, CDF-5), their variables over latitude and longitude read with the CF
//!   conventions (scale, offset, fill values, times "since" a date)
//!
//! What every reader gives is the same: grids, their rows from north to south and their columns from west to east,
//! whatever the file's order. Every size and offset read from a file is checked before it is used: a malformed file is
//! an error, never a panic. JPEG 2000 and PNG packed GRIB2 and NetCDF-4 (HDF5) files are not read.

mod bytes;
pub mod ccsds;
pub mod grib;
pub mod image;
pub mod layer;
pub mod netcdf;
pub mod step;
pub mod street_wind;
pub mod task;
pub mod wind;

#[cfg(isard_api)]
pub mod api;

use isard_data::grids::Grid;

/// The grids of a GRIB2 or classic NetCDF file, by its first bytes
///
/// # Errors
///
/// When the file is of neither kind, or malformed, or packed or laid out in a way not read (see the module)
pub fn read(bytes: &[u8]) -> Result<Vec<Grid>, String> {
    match bytes.get(..4) {
        Some(b"GRIB") => grib::read(bytes),
        Some([b'C', b'D', b'F', _]) => netcdf::read(bytes),
        _ => Err("neither a GRIB2 nor a classic NetCDF file".into()),
    }
}

/// A grid's corner points from its first longitude and its step (degrees east), west put in [-180, 180)
fn west_east(west: f64, step: f64, columns: usize) -> (f64, f64) {
    let west = (west + 180.0).rem_euclid(360.0) - 180.0;

    (west, west + step * (columns.saturating_sub(1)) as f64)
}
