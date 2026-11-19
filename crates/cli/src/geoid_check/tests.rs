use super::*;

#[test]
fn every_grid_has_its_reference_point() {
    // The file the Rust tests read too, against isard's grids (PROJ itself only by the command)
    let fixture: Value = serde_json::from_str(include_str!("../../../../tests/fixtures/geoid.json")).unwrap();
    let points = points(&fixture).unwrap();

    for grid in geoid::grids() {
        assert!(points.iter().any(|p| p.grid == grid.name), "{}", grid.name);
    }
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
