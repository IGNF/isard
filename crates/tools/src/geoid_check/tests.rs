use super::*;

/// Points of the fixture (`tests/fixtures/geoid.json`, which the geodesy crate's tests read whole, every grid's): the
/// mainland's grid and an overseas one
const POINTS: &str = r#"{"points": [
    {"grid": "raf20", "height": 43.7955, "lat": 48.85, "lon": 2.35, "place": "Paris"},
    {"grid": "martinique", "height": -38.249766, "lat": 14.61, "lon": -61.07, "place": "Fort-de-France"}
]}"#;

#[test]
fn points_are_read_on_their_grids() {
    // As the fixture's are read and checked, against isard's grids (PROJ itself only by the command)
    let fixture: Value = serde_json::from_str(POINTS).unwrap();
    let points = points(&fixture).unwrap();

    assert_eq!(points.len(), 2);
    for p in &points {
        let grid = grid_of(p).unwrap();

        assert!(
            (geoid::height(p.lon, p.lat) - p.height).abs() < grid.within + 0.01,
            "{}",
            p.place
        );
    }

    let unknown = Point {
        grid: "tahiti".into(),
        ..points[0].clone()
    };

    assert!(grid_of(&unknown).unwrap_err().contains("no grid `tahiti`"));
}
