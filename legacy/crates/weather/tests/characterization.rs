//! What the weather crate gives before slice 22 moves its particles to the target, recorded in
//! `data/characterization.txt`: a flow's particles stepped for half a second in a view (the grids and the street wind
//! moved first, with their part). The new code must give the same line. With `ISARD_RECORD=1`, the file is written
//! again.

use isard_map::camera::Camera;
use isard_weather::flow::{Flow, Spawn};
use std::fmt::Write;

/// How many values are not numbers, and the sum of the others, rounded to what any platform's arithmetic agrees on
fn digest(values: &[f32]) -> String {
    let missing = values.iter().filter(|x| !x.is_finite()).count();
    let sum: f64 = values.iter().filter(|x| x.is_finite()).map(|&x| f64::from(x)).sum();
    // A sum of what cancels out (a flow across the wind) is zero on every platform, not its last bits
    let sum = if sum.abs() < 1e-6 { 0.0 } else { sum };

    format!("{missing} missing, sum {sum:.5e}")
}

fn particles(lines: &mut String) {
    // A field over western Europe turning round its middle, seen from above at zoom 4
    let (width, height) = (8, 6);
    let mut u = Vec::new();
    let mut v = Vec::new();

    for row in 0..height {
        for column in 0..width {
            u.push((row as f32 - 2.5) * 3.0);
            v.push((3.5 - column as f32) * 2.0);
        }
    }

    let mut camera = Camera::new(5.0, 50.0, 4.0);

    camera.width = 800.0;
    camera.height = 600.0;

    let spawn = Spawn::new(&camera, camera.view_bounds());
    let mut flow = Flow::new(5000, 16);

    flow.set_field(width, height, u, v, &[-10.0, 40.0, 20.0, 60.0]);
    flow.set_style(
        &[0.0, 20.0],
        &[0.0, 0.0, 1.0, 1.0, 1.0, 0.0, 0.0, 1.0],
        [2.0, 1.0, 0.0],
        80.0,
        40.0,
    );

    let mut uploaded = Vec::new();

    for _ in 0..30 {
        flow.step(1.0 / 60.0, &spawn, |row, floats| {
            uploaded.push(row as f32);
            uploaded.extend_from_slice(floats);
        });
    }

    writeln!(
        lines,
        "particles: {} in {} rows, ring {:?}, {} drawn, origin {:.3}, uploaded {} floats: {}",
        flow.particles(),
        flow.rows(),
        flow.ring(),
        flow.drawn(),
        flow.origin(),
        uploaded.len(),
        digest(&uploaded)
    )
    .unwrap();
}

#[test]
fn the_particles_step_as_they_did_before_slice_22() {
    let mut lines = String::new();

    particles(&mut lines);

    let path = format!("{}/data/characterization.txt", env!("CARGO_MANIFEST_DIR"));

    if std::env::var_os("ISARD_RECORD").is_some() {
        std::fs::write(&path, &lines).unwrap();
    }
    assert_eq!(lines, std::fs::read_to_string(&path).unwrap());
}
