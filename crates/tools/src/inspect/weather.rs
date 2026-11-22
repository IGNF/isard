//! A GRIB2 or classic NetCDF file as `isard-weather` reads it (`isard_weather::read`, by its first bytes:
//! `grib::read`, `netcdf::read`): its grids of longitudes and latitudes, each one's name, level, time, size, corners and
//! values, as the map's grid module hands them to a flow or a raster layer.

use isard_weather::Grid;
use std::fmt::Write;

/// Grids listed at most; the others counted
const LISTED: usize = 12;

/// Milliseconds since 1970 as a UTC date and time (`2026-10-21 06:00`)
fn date(millis: f64) -> String {
    let seconds = (millis / 1000.0).floor() as i64;
    let (days, of_day) = (seconds.div_euclid(86_400), seconds.rem_euclid(86_400));
    // Howard Hinnant's days to civil dates, from 1970-01-01
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);

    format!(
        "{year}-{month:02}-{day:02} {:02}:{:02}",
        of_day / 3600,
        of_day % 3600 / 60
    )
}

/// The least, mean and largest of a grid's values, and how many have none
fn stats(values: &[f32]) -> Option<(f32, f64, f32, usize)> {
    let finite = values.iter().filter(|v| v.is_finite());
    let count = finite.clone().count();
    let (min, max, sum) = finite.fold((f32::INFINITY, f32::NEG_INFINITY, 0.0), |(lo, hi, sum), &v| {
        (lo.min(v), hi.max(v), sum + f64::from(v))
    });

    (count > 0).then(|| (min, sum / count as f64, max, values.len() - count))
}

/// A grid's line
fn line(grid: &Grid) -> String {
    let units = grid.units.as_deref().unwrap_or("");
    let what = grid
        .standard_name
        .as_deref()
        .map_or(String::new(), |s| format!(" ({s})"));
    let level = grid
        .level
        .as_ref()
        .map_or(String::new(), |(kind, value)| format!(", {kind} {value}"));
    let time = grid.time.map_or(String::new(), |t| format!(", {}", date(t)));
    let [west, south, east, north] = grid.bounds;
    let values = stats(&grid.values).map_or("no values".to_owned(), |(min, mean, max, none)| {
        let missing = if none > 0 {
            format!(", {none} none")
        } else {
            String::new()
        };

        format!("min {min:.3} mean {mean:.3} max {max:.3} {units}{missing}")
    });

    format!(
        "  {}{what}{level}{time}\n    {} × {}, lon {west} to {east}, lat {south} to {north}; {values}",
        grid.name, grid.width, grid.height
    )
}

/// The report of a GRIB2 or classic NetCDF file
pub fn report(bytes: &[u8]) -> Result<String, String> {
    let grids = isard_weather::read(bytes)?;
    let reader = if bytes.starts_with(b"GRIB") {
        "GRIB2 (isard_weather::grib::read)"
    } else {
        "classic NetCDF (isard_weather::netcdf::read)"
    };
    let mut out = format!(
        "{reader}: {} grids, rows north to south, columns west to east\n",
        grids.len()
    );

    for grid in grids.iter().take(LISTED) {
        let _ = writeln!(out, "{}", line(grid));
    }
    if grids.len() > LISTED {
        let _ = writeln!(out, "  and {} more", grids.len() - LISTED);
    }

    Ok(out.trim_end().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_in_utc() {
        assert_eq!(date(0.0), "1970-01-01 00:00");
        // GFS's run of the Wind example
        assert_eq!(date(1_792_627_200_000.0), "2026-10-22 00:00");
        assert_eq!(date(951_782_400_000.0 + 3_600_000.0 * 13.5), "2000-02-29 13:30");
        assert_eq!(date(-86_400_000.0), "1969-12-31 00:00");
    }

    #[test]
    fn statistics_leave_the_missing_values_out() {
        let (min, mean, max, none) = stats(&[1.0, f32::NAN, 3.0]).unwrap();

        assert_eq!((min, max, none), (1.0, 3.0, 1));
        assert!((mean - 2.0).abs() < 1e-12);
        assert!(stats(&[f32::NAN]).is_none());
    }
}
