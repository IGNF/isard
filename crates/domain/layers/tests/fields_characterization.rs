//! What the legacy weather crate gave before slice 22 moved its readers here, recorded in
//! `data/fields/characterization.txt`: every grid of the crate's files and of the Wind example's (size, bounds, time,
//! how many values are missing, their sum). With `ISARD_RECORD=1`, the file is written again.

use isard_layers::fields::read;
use std::fmt::Write;

/// How many values are not numbers, and the sum of the others, rounded to what any platform's arithmetic agrees on
fn digest(values: &[f32]) -> String {
    let missing = values.iter().filter(|x| !x.is_finite()).count();
    let sum: f64 = values.iter().filter(|x| x.is_finite()).map(|&x| f64::from(x)).sum();
    // A sum of what cancels out (a flow across the wind) is zero on every platform, not its last bits
    let sum = if sum.abs() < 1e-6 { 0.0 } else { sum };

    format!("{missing} missing, sum {sum:.5e}")
}

fn grids(lines: &mut String) {
    let data = format!("{}/data/fields", env!("CARGO_MANIFEST_DIR"));
    let wind = format!(
        "{}/../../../examples/wind/gfs-wind-10m.grib2",
        env!("CARGO_MANIFEST_DIR")
    );
    let files = [
        "arome_ccsds.grib2",
        "gfs_europe_complex.grib2",
        "gfs_europe_simple.grib2",
        "gfs_europe_spatial.grib2",
        "wind_cf.nc",
    ]
    .map(|file| format!("{data}/{file}"));

    for path in files.iter().chain([&wind]) {
        let name = path.rsplit('/').next().unwrap();

        for g in read(&std::fs::read(path).unwrap()).unwrap() {
            writeln!(
                lines,
                "grid {name} {} {:?} {:?} {:?} {}x{} {:?} {:?}: {}",
                g.name,
                g.standard_name,
                g.units,
                g.level,
                g.width,
                g.height,
                g.bounds,
                g.time,
                digest(&g.values)
            )
            .unwrap();
        }
    }
}

#[test]
fn every_grid_is_read_as_the_legacy_crate_read_it() {
    let mut lines = String::new();

    grids(&mut lines);

    let path = format!("{}/data/fields/characterization.txt", env!("CARGO_MANIFEST_DIR"));

    if std::env::var_os("ISARD_RECORD").is_some() {
        std::fs::write(&path, &lines).unwrap();
    }
    assert_eq!(lines, std::fs::read_to_string(&path).unwrap());
}
