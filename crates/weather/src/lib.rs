//! Weather: the fields of a weather or ocean model (a wind's components, a temperature) read from their files into
//! grids of longitudes and latitudes, the wind through a city's streets, the particles a field of velocities carries.
//! No GPU, no I/O: tested natively. A crate of its own because its readers are a WebAssembly module of their own
//! (`module`), loaded only when a map reads a grid.
//!
//! - `grib`: GRIB2 messages (edition 2) on a regular latitude/longitude grid (template 3.0), their values packed simply
//!   (5.0), in groups (5.2) or in groups of spatial differences (5.3, NOAA's GFS), with or without a bitmap
//! - `netcdf`: classic NetCDF files (CDF-1, CDF-2, CDF-5), their variables over latitude and longitude read with the CF
//!   conventions (scale, offset, fill values, times "since" a date)
//! - `ccsds`: the CCSDS lossless decompression of GRIB2's data template 5.42 (libaec's algorithm)
//! - `time`: dates and CF times to milliseconds since 1970
//! - `street`: the wind through a city's streets, as a potential flow round its buildings' footprints
//! - `flow`: the particles of the flow layers (wind maps, currents) carried by a field of velocities, drawn by the
//!   engine's flow layer
//! - `module` (feature `module`): the entry point of the grid module, run by the decoding workers
//!
//! What every reader gives is the same: `Grid`s, their rows from north to south and their columns from west to east,
//! whatever the file's order. Every size and offset read from a file is checked before it is used: a malformed file is
//! an error, never a panic. JPEG 2000 and PNG packed GRIB2 and NetCDF-4 (HDF5) files are not read; CCSDS packed GRIB2
//! (Météo-France's AROME, ECMWF's open data) is.

#![forbid(unsafe_code)]

pub mod ccsds;
pub mod flow;
pub mod grib;
#[cfg(feature = "module")]
mod module;
pub mod netcdf;
pub mod street;
pub mod time;

/// A field on a grid of longitudes and latitudes: `width` × `height` values, row after row from north to south, each
/// from west to east; not a number where there is none
#[derive(Clone, Debug, Default)]
pub struct Grid {
    /// What it is: a GRIB2 parameter's short name (`UGRD`, `VGRD`, `TMP`…), a NetCDF variable's name
    pub name: String,
    /// The CF standard name (`eastward_wind`…), when the file gives one or the parameter is known
    pub standard_name: Option<String>,
    /// Its units (`m s-1`, `K`…), when known
    pub units: Option<String>,
    /// The level: its kind (`height above ground`, `isobaric`…) and value (metres, pascals…), when the file gives one
    pub level: Option<(String, f64)>,
    /// When it is valid (milliseconds since 1970, UTC), when the file gives it
    pub time: Option<f64>,
    /// Columns, from west to east
    pub width: usize,
    /// Rows, from north to south
    pub height: usize,
    /// The longitudes and latitudes of the corner points: west, south, east, north (degrees; west in [-180, 180))
    pub bounds: [f64; 4],
    /// `width` × `height` values, row after row
    pub values: Vec<f32>,
}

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
