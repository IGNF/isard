//! A velocity's fields: a wind's (or a current's) east and north components on one grid, at the model's hours, paired
//! from the grids a file holds (`wind_fields`), and the velocity they give at a place and a time (`wind_at`).

use isard_data::grids::Grid;
use isard_graphic_engine::scene::flow::{Around, goes_round};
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
    /// The member of an ensemble (default the first found)
    #[cfg_attr(isard_api, api(ts = "number"))]
    pub member: Option<i32>,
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

/// The usual name of the north component of the east component `east`: `v100` of `u100`, `VGRD` of `UGRD`,
/// `northward_wind` of `eastward_wind`
fn north_of(east: &str) -> String {
    if let Some(rest) = east.strip_prefix('u') {
        return format!("v{rest}");
    }
    if let Some(rest) = east.strip_prefix('U') {
        return format!("V{rest}");
    }

    east.replace("east", "north")
}

/// The north component of `east` among `grids`: at its time, its level and its place, of its member. Of several (the
/// winds at 10 m and 100 m without a level), the one its name calls for (`north_of`)
fn north_component<'a>(east: &Grid, grids: &'a [Grid], name: Option<&str>) -> Result<Option<&'a Grid>, String> {
    let found: Vec<&Grid> = grids
        .iter()
        .filter(|g| {
            is_component(g, &NORTH, name)
                && g.time == east.time
                && g.level == east.level
                && g.member == east.member
                && (g.width, g.height, g.bounds) == (east.width, east.height, east.bounds)
        })
        .collect();

    if let [] | [_] = found[..] {
        return Ok(found.first().copied());
    }

    let north = north_of(&east.name);
    let named = found.iter().find(|g| g.name == north).copied();

    named.map(Some).ok_or_else(|| {
        let candidates: Vec<&str> = found.iter().map(|g| g.name.as_str()).collect();

        format!(
            "several north components for {} ({}): name one",
            east.name,
            candidates.join(", ")
        )
    })
}

/// The fields of a flow layer from grids: their east and north components (by their standard names `eastward_wind`…
/// or names `UGRD`, `u10`…; `which` names them) paired by time, level, ensemble member and place, sorted by time. One
/// component at one level, of one member and over one region: those of the first found that `which` allows (a model's
/// 10 m wind)
///
/// # Errors
///
/// Several north components for an east one, none with its name
pub fn wind_fields(grids: &[Grid], which: &WindComponents) -> Result<Vec<TimedField>, String> {
    let easts: Vec<&Grid> = grids
        .iter()
        .filter(|g| {
            is_component(g, &EAST, which.u.as_deref())
                && which.level.as_ref().is_none_or(|level| g.level.as_ref() == Some(level))
                && which.member.is_none_or(|member| g.member == Some(member))
        })
        .collect();
    let Some(&first) = easts.first() else {
        return Ok(Vec::new());
    };
    let of_the_first = |g: &Grid| {
        (&g.name, &g.level, g.member, g.width, g.height, g.bounds)
            == (
                &first.name,
                &first.level,
                first.member,
                first.width,
                first.height,
                first.bounds,
            )
    };
    let mut fields = Vec::new();

    for east in easts.into_iter().filter(|g| of_the_first(g)) {
        if let Some(north) = north_component(east, grids, which.v.as_deref())? {
            fields.push(TimedField {
                time: east.time.unwrap_or(0.0),
                field: FlowField {
                    width: east.width,
                    height: east.height,
                    u: east.values.clone(),
                    v: north.values.clone(),
                    bounds: east.bounds,
                },
            });
        }
    }

    fields.sort_by(|a, b| a.time.total_cmp(&b.time));

    Ok(fields)
}

/// A field's velocity at a place (bilinear, as the particles read it: `flow::Around`), none outside it or where it has
/// none
#[must_use]
pub fn sample(field: &FlowField, lon: f64, lat: f64) -> Option<[f64; 2]> {
    let size = (field.width, field.height);
    let around = Around::of(size, field.bounds, goes_round(field.width, field.bounds), (lon, lat))?;
    let velocity = [around.mean(&field.u), around.mean(&field.v)];

    velocity.iter().all(|x| x.is_finite()).then_some(velocity)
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
            member: None,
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
        let fields = wind_fields(&grids, &WindComponents::default()).expect("pairs");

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
        let fields = wind_fields(&grids, &WindComponents::default()).expect("pairs");

        assert_eq!(wind_at(&fields, 5.0, 0.5, 0.5), Some([2.0, 2.0]));
        assert_eq!(wind_at(&fields, 50.0, 0.5, 0.5), Some([4.0, 2.0]));
        assert_eq!(wind_at(&fields, 5.0, 3.0, 0.5), None);
    }

    #[test]
    fn a_regional_field_across_the_antimeridian_is_read_on_both_its_sides() {
        let field = FlowField {
            width: 3,
            height: 2,
            u: vec![1.0, 2.0, 3.0, 1.0, 2.0, 3.0],
            v: vec![0.0; 6],
            bounds: [170.0, -20.0, 190.0, -10.0],
        };

        // Fiji's side: 185° east
        assert_eq!(sample(&field, -175.0, -15.0), Some([2.5, 0.0]));
        assert_eq!(sample(&field, 175.0, -15.0), Some([1.5, 0.0]));
        assert_eq!(sample(&field, -165.0, -15.0), None);
    }

    /// What the fields found hold at their first point
    fn firsts(grids: &[Grid], which: &WindComponents) -> Result<Vec<(f32, f32)>, String> {
        let fields = wind_fields(grids, which)?;

        Ok(fields.iter().map(|f| (f.field.u[0], f.field.v[0])).collect())
    }

    #[test]
    fn a_member_of_an_ensemble_is_paired_with_itself() {
        let of = |member: i32, grid: Grid| Grid {
            member: Some(member),
            ..grid
        };
        let grids = [
            of(1, grid("UGRD", 0.0, 1.0)),
            of(2, grid("VGRD", 0.0, 20.0)),
            of(2, grid("UGRD", 0.0, 2.0)),
            of(1, grid("VGRD", 0.0, 10.0)),
        ];
        let second = WindComponents {
            member: Some(2),
            ..WindComponents::default()
        };

        assert_eq!(firsts(&grids, &WindComponents::default()), Ok(vec![(1.0, 10.0)]));
        assert_eq!(firsts(&grids, &second), Ok(vec![(2.0, 20.0)]));
    }

    #[test]
    fn components_of_one_standard_name_are_paired_by_their_names() {
        let grids = ["u10", "v10", "u100", "v100"].map(|name| Grid {
            standard_name: Some(
                if name.starts_with('u') {
                    "eastward_wind"
                } else {
                    "northward_wind"
                }
                .into(),
            ),
            level: None,
            ..grid(name, 0.0, name[1..].parse().expect("its height"))
        });
        let named = |u: &str| WindComponents {
            u: Some(u.into()),
            ..WindComponents::default()
        };

        assert_eq!(firsts(&grids, &WindComponents::default()), Ok(vec![(10.0, 10.0)]));
        assert_eq!(firsts(&grids, &named("u100")), Ok(vec![(100.0, 100.0)]));

        // No name to tell them apart: said, rather than the first taken
        let mut unnamed = grids;

        unnamed[0].name = "wind_x".into();
        let error = firsts(&unnamed, &named("wind_x")).expect_err("two candidates");

        assert!(error.contains("v10, v100"), "{error}");
    }

    #[test]
    fn components_over_two_regions_of_one_size_are_not_mixed() {
        let elsewhere = |name: &str, value: f32| Grid {
            bounds: [10.0, 0.0, 11.0, 1.0],
            ..grid(name, 0.0, value)
        };
        let grids = [
            grid("u10", 0.0, 1.0),
            elsewhere("v10", 20.0),
            elsewhere("u10", 2.0),
            grid("v10", 0.0, 10.0),
        ];

        assert_eq!(firsts(&grids, &WindComponents::default()), Ok(vec![(1.0, 10.0)]));
    }

    #[test]
    fn a_missing_point_beside_a_place_does_not_hide_the_wind_there() {
        let field = FlowField {
            width: 2,
            height: 2,
            u: vec![3.0, f32::NAN, 3.0, f32::NAN],
            v: vec![4.0, f32::NAN, 4.0, f32::NAN],
            bounds: [0.0, 0.0, 1.0, 1.0],
        };

        assert_eq!(sample(&field, 0.0, 0.5), Some([3.0, 4.0]));
        assert_eq!(sample(&field, 0.5, 0.5), None);
    }
}
