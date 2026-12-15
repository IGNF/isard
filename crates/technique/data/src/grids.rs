//! Values on a grid of longitudes and latitudes: a field of a weather or ocean model (a wind's component, a
//! temperature), whatever file it was read from (`isard_layers::fields` reads GRIB2 and NetCDF into it).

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
