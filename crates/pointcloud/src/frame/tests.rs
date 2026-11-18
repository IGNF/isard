use super::*;
use isard_geodesy::body as geodesy;

/// A grid over a square of plate carrée degrees standing for a projected CRS: lon = x, lat = y
fn degrees(min: [f64; 2], max: [f64; 2], side: usize, anchor: DVec3) -> Grid {
    let nodes = Grid::nodes(min, max, side);

    Grid {
        min,
        max,
        side,
        vertical_scale: 1.0,
        base: nodes
            .iter()
            .map(|&[x, y]| geodesy::to_ecef(x, y, 0.0) - anchor)
            .collect(),
        up: nodes.iter().map(|&[x, y]| geodesy::enu(x, y)[2]).collect(),
    }
}

#[test]
fn interpolated_points_are_exact_to_the_millimetre() {
    // A square of about 1 km around Notre-Dame de Paris, 9 nodes a side
    let anchor = geodesy::to_ecef(2.35, 48.853, 0.0);
    let (min, max) = ([2.343, 48.849], [2.357, 48.858]);
    let grid = degrees(min, max, 9, anchor);

    for (k, z) in [(0, 0.0), (1, 35.0), (2, 120.0), (3, -20.0)] {
        let (x, y) = (2.3431 + 0.0037 * f64::from(k), 48.8491 + 0.0021 * f64::from(k));
        let exact = geodesy::to_ecef(x, y, z) - anchor;
        let error = (grid.point(x, y, z) - exact).length();

        assert!(error < 1e-3, "{error} m at {x}, {y}, {z}");
    }
    // The numbers handed over give back the grid
    assert_eq!(Grid::parse(&grid.numbers()).unwrap(), grid);
}

#[test]
fn points_past_the_square_carry_on_from_its_edge() {
    let anchor = geodesy::to_ecef(2.35, 48.853, 0.0);
    let grid = degrees([2.343, 48.849], [2.357, 48.858], 3, anchor);
    let (x, y) = (2.3425, 48.8586);
    let error = (grid.point(x, y, 10.0) - (geodesy::to_ecef(x, y, 10.0) - anchor)).length();

    assert!(error < 0.05, "{error}");
}

#[test]
fn malformed_numbers_are_errors() {
    let grid = degrees([0.0, 0.0], [1.0, 1.0], 2, DVec3::ZERO);
    let numbers = grid.numbers();

    assert!(Grid::parse(&numbers[..10]).is_err());

    let mut bad = numbers.clone();

    bad[4] = 1.0;
    assert!(Grid::parse(&bad).is_err());

    let mut bad = numbers.clone();

    bad[4] = 2.5;
    assert!(Grid::parse(&bad).is_err());

    let mut bad = numbers.clone();

    bad[9] = f64::NAN;
    assert!(Grid::parse(&bad).is_err());

    let mut bad = numbers;

    bad[2] = -1.0;
    assert!(Grid::parse(&bad).is_err());
}
