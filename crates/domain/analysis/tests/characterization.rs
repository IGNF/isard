//! The flows of a wind blowing to the east and of one blowing to the north round two blocks, against those recorded in
//! `data/characterization.txt`: they hold the solver's results as they are, they do not check them against another.
//! With `ISARD_RECORD=1`, the file is written again.

use isard_analysis::street_wind;
use std::fmt::Write;

/// How many values are not numbers, and the sum of the others, rounded to what any platform's arithmetic agrees on
fn digest(values: &[f32]) -> String {
    let missing = values.iter().filter(|x| !x.is_finite()).count();
    let sum: f64 = values.iter().filter(|x| x.is_finite()).map(|&x| f64::from(x)).sum();
    // A sum of what cancels out (a flow across the wind) is zero on every platform, not its last bits
    let sum = if sum.abs() < 1e-6 { 0.0 } else { sum };

    format!("{missing} missing, sum {sum:.5e}")
}

fn streets(lines: &mut String) {
    // Two blocks with a narrow street between them (the crate's unit test's)
    let (w, h) = (40, 30);
    let mut points = Vec::new();
    let block = |points: &mut Vec<f64>, (x0, y0, x1, y1): (f64, f64, f64, f64)| {
        points.extend([x0, y0, x1, y0, x1, y1, x0, y1]);
    };

    block(&mut points, (18.0, 5.0, 22.0, 14.0));
    block(&mut points, (18.0, 16.0, 22.0, 25.0));

    let solid = street_wind::mask(&points, &[0, 4, 8], &[0, 1, 2], w, h);

    writeln!(
        lines,
        "street mask: {} solid",
        solid.iter().map(|&m| usize::from(m)).sum::<usize>()
    )
    .unwrap();
    for east in [true, false] {
        let (u, v) = street_wind::flow(&solid, w, h, east, 400);

        writeln!(lines, "street flow east {east}: u {}, v {}", digest(&u), digest(&v)).unwrap();
    }
}

#[test]
fn the_streets_flows_are_the_recorded_ones() {
    let mut lines = String::new();

    streets(&mut lines);

    let path = format!("{}/data/characterization.txt", env!("CARGO_MANIFEST_DIR"));

    if std::env::var_os("ISARD_RECORD").is_some() {
        std::fs::write(&path, &lines).unwrap();
    }
    assert_eq!(lines, std::fs::read_to_string(&path).unwrap());
}
