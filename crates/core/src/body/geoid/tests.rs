use super::*;

/// The kept nodes' error against the full grid (`scripts/geoid.ts`), plus a centimetre of rounding
fn assert_near(lon: f64, lat: f64, expected: f64, within: f64) {
    let h = height(lon, lat);

    assert!((h - expected).abs() < within, "{lon} {lat}: {h}, PROJ {expected}");
}

#[test]
fn matches_proj() {
    // PROJ 9.8 with each territory's full grid:
    // echo "lon lat 0" | cs2cs +proj=longlat +ellps=GRS80 +geoidgrids=<grid> +vunits=m +to +proj=longlat
    // +ellps=GRS80 +vunits=m
    for (lon, lat, expected) in [(2.35, 48.85, 43.7955), (3.06, 50.63, 43.944), (6.87, 45.92, 52.897)] {
        assert_near(lon, lat, expected, 0.34); // fr_ign_RAF20.tif
    }

    for (lon, lat, expected, within) in [
        (-61.66, 16.04, -39.3925, 0.07), // Guadeloupe, la Soufrière: fr_ign_RAGTBT2016.tif
        (-61.53, 16.24, -40.5348, 0.07), // Pointe-à-Pitre
        (-61.07, 14.61, -38.2498, 0.09), // Martinique, Fort-de-France: fr_ign_RAMART2016.tif
        (-61.17, 14.81, -38.4031, 0.09), // Montagne Pelée
        (-63.08, 18.07, -43.2672, 0.04), // Saint-Martin, Marigot: fr_ign_gg10_smv2.tif
        (-52.33, 4.94, -34.4787, 0.11),  // French Guiana, Cayenne: fr_ign_ggguy15.tif
        (-54.03, 3.64, -31.8153, 0.11),  // Maripasoula
        (55.45, -20.88, 3.1630, 0.02),   // Réunion, Saint-Denis: fr_ign_RAR07_bl.tif
        (55.48, -21.10, 7.0070, 0.02),   // Piton des Neiges
        (45.23, -12.78, -19.7108, 0.02), // Mayotte, Mamoudzou: fr_ign_ggm04v1.tif
        (-56.18, 46.78, -1.3918, 0.09),  // Saint-Pierre: fr_ign_RASPM2018.tif
        (-61.07, 16.31, -44.2649, 0.06), // La Désirade: fr_ign_RALD2016.tif
        (-61.58, 15.86, -40.0024, 0.05), // Les Saintes, Terre-de-Haut: fr_ign_RALS2016.tif
        (-61.31, 15.88, -40.4449, 0.04), // Marie-Galante, Grand-Bourg: fr_ign_RAMG2016.tif
        (-62.85, 17.90, -42.6022, 0.08), // Saint-Barthélemy, Gustavia: fr_ign_gg10_sbv2.tif
    ] {
        assert_near(lon, lat, expected, within);
    }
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
