//! A velocity's fields: a wind's (or a current's) east and north components on one grid, at the model's hours, paired
//! from the grids a file holds (`wind_fields`), and the velocity they give at a place and a time (`wind_at`).

use isard_data::grids::Grid;
use isard_map::time::steps;

/// A field of velocities: `width` × `height` points, from west to east and from north to south (row after row), the
/// east (`u`) and north (`v`) components at each (m/s; not a number: none there), the corner points at `bounds` (west,
/// south, east, north, degrees). A last column one step short of 360° goes round the world (a global model's grid)
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(isard_api, api(interface))]
pub struct FlowField {
    /// Points from west to east
    #[cfg_attr(isard_api, api(ts = "number"))]
    pub width: usize,
    /// Points from north to south
    #[cfg_attr(isard_api, api(ts = "number"))]
    pub height: usize,
    /// East components (m/s), row after row
    #[cfg_attr(isard_api, api(ts = "Float32Array | readonly number[]"))]
    pub u: Vec<f32>,
    /// North components (m/s), row after row
    #[cfg_attr(isard_api, api(ts = "Float32Array | readonly number[]"))]
    pub v: Vec<f32>,
    /// The longitudes and latitudes of the corner points: west, south, east, north (degrees)
    #[cfg_attr(isard_api, api(ts = "[west: number, south: number, east: number, north: number]"))]
    pub bounds: [f64; 4],
}

/// A field at a time: one of a model's hours (milliseconds since 1970; 0 for a field alone)
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(isard_api, api(interface))]
pub struct TimedField {
    /// When it is valid (milliseconds since 1970)
    #[cfg_attr(isard_api, api(ts = "Date | number"))]
    pub time: f64,
    /// The field then
    pub field: FlowField,
}

/// Which grids `wind_fields` pairs: the east and north components by name (else by their standard names, or the
/// names models give them), at a level (else the first found)
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(isard_api, api(interface))]
pub struct WindComponents {
    /// The east component's name (`UGRD`, `u10`…)
    pub u: Option<String>,
    /// The north component's name (`VGRD`, `v10`…)
    pub v: Option<String>,
    /// The level: its kind (`height above ground`, `isobaric`…) and value (metres, pascals…)
    #[cfg_attr(isard_api, api(ts = "{ kind: string; value: number }"))]
    pub level: Option<(String, f64)>,
}

/// The names of an east component: CF standard names, GRIB2 short names, NetCDF variables' usual names
const EAST: [&str; 8] = [
    "eastward_wind",
    "eastward_sea_water_velocity",
    "UGRD",
    "UOGRD",
    "u10",
    "u",
    "uo",
    "ugrd",
];
/// The names of a north component
const NORTH: [&str; 8] = [
    "northward_wind",
    "northward_sea_water_velocity",
    "VGRD",
    "VOGRD",
    "v10",
    "v",
    "vo",
    "vgrd",
];

/// Whether `grid` is the component named `name`, or without a name one of `names` by its standard name or its name
fn is_component(grid: &Grid, names: &[&str], name: Option<&str>) -> bool {
    match name {
        Some(name) => grid.name == name,
        None => {
            grid.standard_name.as_deref().is_some_and(|s| names.contains(&s)) || names.contains(&grid.name.as_str())
        }
    }
}

/// The fields of a flow layer from grids: their east and north components (by their standard names `eastward_wind`…
/// or names `UGRD`, `u10`…; `which` names them) paired by time and level on one grid, at a level (by default the first
/// one found: a model's 10 m wind), sorted by time
#[must_use]
pub fn wind_fields(grids: &[Grid], which: &WindComponents) -> Vec<TimedField> {
    let easts: Vec<&Grid> = grids
        .iter()
        .filter(|g| is_component(g, &EAST, which.u.as_deref()))
        .collect();
    let level = match &which.level {
        Some(level) => Some(level.clone()),
        None => easts.first().and_then(|g| g.level.clone()),
    };
    let mut fields: Vec<TimedField> = easts
        .into_iter()
        .filter(|u| u.level == level)
        .filter_map(|u| {
            let v = grids.iter().find(|g| {
                is_component(g, &NORTH, which.v.as_deref())
                    && g.time == u.time
                    && g.level == level
                    && g.width == u.width
                    && g.height == u.height
            })?;

            Some(TimedField {
                time: u.time.unwrap_or(0.0),
                field: FlowField {
                    width: u.width,
                    height: u.height,
                    u: u.values.clone(),
                    v: v.values.clone(),
                    bounds: u.bounds,
                },
            })
        })
        .collect();

    fields.sort_by(|a, b| a.time.total_cmp(&b.time));

    fields
}

/// A field's velocity at a place (bilinear; round the world for a global grid), none outside it or where it has none
#[must_use]
pub fn sample(field: &FlowField, lon: f64, lat: f64) -> Option<[f64; 2]> {
    let (width, height) = (field.width, field.height);
    let [west, south, east, north] = field.bounds;

    if width == 0 || height == 0 {
        return None;
    }

    let step = (east - west) / (width.max(2) - 1) as f64;
    let wraps = (east - west + step - 360.0).abs() < step / 2.0;
    let fx = if wraps {
        (lon - west).rem_euclid(360.0) / step
    } else {
        (lon - west) / step
    };
    let fy = (north - lat) / (north - south) * (height - 1) as f64;
    let last_column = if wraps { width } else { width - 1 } as f64;

    if !(0.0..=(height - 1) as f64).contains(&fy) || !(0.0..=last_column).contains(&fx) {
        return None;
    }

    let (x0, y0) = (fx.floor() as usize, fy.floor() as usize);
    let (tx, ty) = (fx - x0 as f64, fy - y0 as f64);
    let column = |c: usize| if wraps { c % width } else { c.min(width - 1) };
    let at = |grid: &[f32], r: usize, c: usize| {
        grid.get(r.min(height - 1) * width + column(c))
            .map_or(f64::NAN, |&x| f64::from(x))
    };
    let mix = |grid: &[f32]| {
        (at(grid, y0, x0) * (1.0 - tx) + at(grid, y0, x0 + 1) * tx) * (1.0 - ty)
            + (at(grid, y0 + 1, x0) * (1.0 - tx) + at(grid, y0 + 1, x0 + 1) * tx) * ty
    };
    let (u, v) = (mix(&field.u), mix(&field.v));

    (u.is_finite() && v.is_finite()).then_some([u, v])
}

/// The velocity at a place and a time (east and north, m/s) from a model's fields sorted by time: between two of its
/// hours, the mix of the two (the first alone before them, the last after them); none outside the fields or where they
/// have none. The wind far away of a city's streets, as a clock runs
#[must_use]
pub fn wind_at(fields: &[TimedField], time: f64, lon: f64, lat: f64) -> Option<[f64; 2]> {
    let times: Vec<f64> = fields.iter().map(|f| f.time).collect();
    let (before, after) = steps::around(&times, time);
    let a = &fields[before?];
    let at = sample(&a.field, lon, lat)?;
    let Some(b) = after.map(|i| &fields[i]) else {
        return Some(at);
    };
    let Some(next) = sample(&b.field, lon, lat) else {
        return Some(at);
    };
    let k = (time - a.time) / (b.time - a.time);

    Some([at[0] + (next[0] - at[0]) * k, at[1] + (next[1] - at[1]) * k])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A grid of 2 × 2 points over a degree, all at `value`
    fn grid(name: &str, time: f64, value: f32) -> Grid {
        Grid {
            name: name.into(),
            standard_name: None,
            units: None,
            level: Some(("height above ground".into(), 10.0)),
            time: Some(time),
            width: 2,
            height: 2,
            bounds: [0.0, 0.0, 1.0, 1.0],
            values: vec![value; 4],
        }
    }

    #[test]
    fn the_components_are_paired_by_time_and_sorted() {
        let grids = [
            grid("UGRD", 20.0, 1.0),
            grid("VGRD", 10.0, 4.0),
            grid("UGRD", 10.0, 3.0),
            grid("VGRD", 20.0, 2.0),
            grid("TMP", 10.0, 280.0),
        ];
        let fields = wind_fields(&grids, &WindComponents::default());

        assert_eq!(fields.iter().map(|f| f.time).collect::<Vec<_>>(), [10.0, 20.0]);
        assert_eq!((fields[0].field.u[0], fields[0].field.v[0]), (3.0, 4.0));
    }

    #[test]
    fn the_wind_between_two_hours_is_their_mix() {
        let grids = [
            grid("u10", 0.0, 0.0),
            grid("v10", 0.0, 2.0),
            grid("u10", 10.0, 4.0),
            grid("v10", 10.0, 2.0),
        ];
        let fields = wind_fields(&grids, &WindComponents::default());

        assert_eq!(wind_at(&fields, 5.0, 0.5, 0.5), Some([2.0, 2.0]));
        assert_eq!(wind_at(&fields, 50.0, 0.5, 0.5), Some([4.0, 2.0]));
        assert_eq!(wind_at(&fields, 5.0, 3.0, 0.5), None);
    }
}
