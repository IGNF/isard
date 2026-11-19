use super::*;

#[test]
fn matches_proj() {
    // The reference points of tests/fixtures/geoid.json (`isard proj-check`: PROJ's `cct` with each territory's full
    // grid), within the error of the kept nodes the manifest gives (`within`) and a centimetre of rounding
    let manifest = manifest::parse(include_str!("../../data/geoid/grids.json")).unwrap();
    let fixture: serde_json::Value =
        serde_json::from_str(include_str!("../../../../tests/fixtures/geoid.json")).unwrap();
    let points = fixture["points"].as_array().unwrap();
    let failures: Vec<String> = points
        .iter()
        .filter_map(|point| {
            let name = point["grid"].as_str().unwrap();
            let grid = manifest.grids.iter().find(|g| g.name == name)?;
            let (lon, lat, expected) = (
                point["lon"].as_f64().unwrap(),
                point["lat"].as_f64().unwrap(),
                point["height"].as_f64().unwrap(),
            );
            let h = height(lon, lat);

            ((h - expected).abs() >= grid.within + 0.01)
                .then(|| format!("{name} at {lon}, {lat}: {h}, PROJ {expected}"))
        })
        .collect();

    // Every grid tested
    assert!(
        manifest
            .grids
            .iter()
            .all(|g| points.iter().any(|p| p["grid"].as_str() == Some(g.name.as_str())))
    );
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn edges() {
    // Each grid's north-west node, its edge held within the margin where no other grid is near
    for grid in &GRIDS.around {
        assert!(
            (height(grid.bounds.west, grid.bounds.north) - grid.node(0, 0)).abs() < 1e-9,
            "{}",
            grid.bounds.west
        );
    }

    assert!((height(-5.5, 51.5) - 53.87).abs() < 0.01);
    assert!((height(9.0, 41.5) - height(8.5, 42.0)).abs() < 1e-9);
    assert!((height(55.14 - 0.5, -21.0) - height(55.14, -21.0)).abs() < 1e-9);
    assert!((height(-57.0, 47.0) - height(-56.52, 47.0)).abs() < 1e-9);

    // An island's grid meets the one below at its edge, and is its own at its middle
    for island in &GRIDS.islands {
        let Bounds {
            west,
            east,
            south,
            north,
        } = island.bounds;
        let (lon, lat) = (f64::midpoint(west, east), f64::midpoint(south, north));

        assert!((height(west, north) - around(&GRIDS.around, west, north)).abs() < 1e-9);
        assert!((height(lon, lat) - island.value(lon, lat)).abs() < 1e-9);
    }

    // A box reached where a grid is in reach of it, and only there
    assert!(reaches(9.0, 41.0, 12.4, 45.0) && reaches(-58.0, 10.0, -57.0, 20.0) && reaches(58.0, -25.0, 59.0, -15.0));
    assert!(!reaches(-30.0, 30.0, -20.0, 40.0) && !reaches(60.0, -25.0, 61.0, -15.0));
    assert!(height(12.49, 45.0) > 0.0 && height(59.9, -21.0) > 0.0);

    // Nothing far from France, nor for non-finite input
    assert!(height(-40.0, 0.0).abs() < f64::EPSILON && height(100.0, 30.0).abs() < f64::EPSILON);
    assert!(height(f64::NAN, 45.0).abs() < f64::EPSILON && height(2.0, f64::INFINITY).abs() < f64::EPSILON);
}

/// No jump between two places `step` apart larger than `most` along a line from `from`, `steps` times
fn assert_continuous(from: (f64, f64), step: (f64, f64), steps: u32, most: f64) {
    let mut previous = height(from.0, from.1);

    for i in 1..=steps {
        let (lon, lat) = (from.0 + f64::from(i) * step.0, from.1 + f64::from(i) * step.1);
        let h = height(lon, lat);

        assert!((h - previous).abs() < most, "{lon} {lat}: step {}", h - previous);
        previous = h;
    }
}

#[test]
fn continuous_everywhere() {
    // Small steps along lines crossing the grids, their margin and the fade: no jump larger than the slope allows
    for lat in [30.0, 38.5, 41.0, 45.0, 51.5, 52.0, 56.0] {
        assert_continuous((-15.0, lat), (0.01, 0.0), 3000, 0.5);
    }

    for lon in [-12.0, -6.0, 0.0, 8.5, 10.0, 13.0] {
        assert_continuous((lon, 34.0), (0.0, 0.01), 2400, 0.5);
    }

    // Overseas, finer steps across each grid and the islands' edges: the Antilles, French Guiana, Réunion,
    // Mayotte, Saint Pierre and Miquelon
    for lat in [
        14.3, 14.6, 15.0, 15.85, 15.9, 16.0, 16.3, 16.589, 17.9, 18.0, 18.1, 20.0,
    ] {
        assert_continuous((-66.0, lat), (0.001, 0.0), 7000, 0.12);
    }

    for lon in [-63.1, -62.95, -62.85, -62.0, -61.7, -61.6, -61.3, -61.1, -61.0, -60.9] {
        assert_continuous((lon, 12.0), (0.0, 0.001), 8000, 0.12);
    }

    for (from, step) in [
        ((-58.0, 2.0), (0.001, 0.001)),
        ((-55.5, 6.5), (0.001, -0.001)),
        ((54.0, -20.0), (0.001, -0.0005)),
        ((55.0, -21.5), (0.0005, 0.001)),
        ((44.0, -12.0), (0.001, -0.0005)),
        ((-57.5, 46.0), (0.0005, 0.001)),
    ] {
        assert_continuous(from, step, 4000, 0.12);
    }
}
