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

/// Points of the fixture (`tests/fixtures/crs.json`, which the geodesy crate's tests read whole): a conic, a
/// transverse south of the equator, a polar stereographic its convergence past 90°
const POINTS: &str = r#"{"points": [
    {"code": 2154, "convergence": -0.47447492, "lat": 48.8462, "lon": 2.3461, "place": "the Panthéon", "scale": 0.99988505, "x": 652011.881683, "y": 6860882.565485},
    {"code": 32740, "convergence": 0.55238771, "lat": -20.8789, "lon": 55.4504, "place": "Saint-Denis of Réunion", "scale": 0.9999211, "x": 338807.609393, "y": 7690477.745333},
    {"code": 3031, "convergence": -166.67, "lat": -77.85, "lon": 166.67, "place": "McMurdo", "scale": 0.9837858, "x": 305467.162732, "y": -1289201.537714}
]}"#;

#[test]
fn points_within_their_tolerances() {
    // As the fixture's are read and checked, against isard's projections (PROJ itself only by the command)
    let fixture: Value = serde_json::from_str(POINTS).unwrap();
    let points = points(&fixture).unwrap();

    assert_eq!(points.len(), 3);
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
