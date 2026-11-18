use super::*;

/// What `proj -V` prints for a point (abridged)
const VERBOSE: &str = "#Lambert Conformal Conic
Longitude: 2d20'45.96\"E [ 2.3461 ]
Latitude:  48d50'46.32\"N [ 48.8462 ]
Easting (x):   652011.88
Meridian scale (h) : 0.99988505  ( -0.01149 % error )
Parallel scale (k) : 0.99988505  ( -0.01149 % error )
Convergence : -0d28'28.11\" [ -0.47447492 ]
";

#[test]
fn proj_verbose_read() {
    assert_eq!(verbose_numbers(VERBOSE, "Convergence"), [-0.474_474_92]);
    assert_eq!(verbose_numbers(VERBOSE, "Longitude"), [2.3461]);
    assert_eq!(verbose_values(VERBOSE, "Parallel scale (k)"), [0.999_885_05]);
}

#[test]
fn the_fixture_within_its_tolerances() {
    // The file the Rust and TypeScript tests read, against isard's projections (PROJ itself only by the command)
    let fixture: Value = serde_json::from_str(include_str!("../../../../tests/fixtures/crs.json")).unwrap();
    let points = points(&fixture).unwrap();

    assert!(points.len() > 70);
    for p in &points {
        let d = deviation(p).unwrap();

        assert!(d.iter().zip(TOLERANCES).all(|(d, t)| *d < t), "EPSG:{} {d:?}", p.code);
    }
    // Written as read
    let again: Vec<Point> = points
        .iter()
        .map(point_json)
        .map(|p| super::points(&json!({ "points": [p] })).unwrap().remove(0))
        .collect();

    assert_eq!(again, points);
}
