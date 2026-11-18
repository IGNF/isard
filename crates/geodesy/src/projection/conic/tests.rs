use super::*;

#[test]
fn lambert_93_forward_and_back() {
    // Against PROJ: `projection/tests.rs`. Here the origin, and points round France back to themselves
    let l93 = Conic::from_epsg(2154).unwrap();
    let o = l93.forward(3.0, 46.5);

    assert!((o - DVec2::new(700_000.0, 6_600_000.0)).length() < 1e-6, "{o}");

    for (lon, lat) in [(2.35, 48.85), (-4.5, 48.4), (7.75, 48.58), (9.4, 42.0)] {
        let back = l93.inverse(l93.forward(lon, lat));

        assert!((back - DVec2::new(lon, lat)).length() < 1e-9, "{back}");
    }
}

#[test]
fn its_convergence_and_scale() {
    let l93 = Conic::from_epsg(2154).unwrap();
    // On the central meridian the grid's north is the north; east of it, turned clockwise; the scale true on the
    // standard parallels, below 1 between them
    let (on, k) = l93.convergence_and_scale(3.0, 46.5);

    assert!(on.abs() < 1e-12 && k < 1.0, "{on} {k}");

    let (east, k) = l93.convergence_and_scale(7.75, 49.0);

    assert!(east > 0.0, "{east}");
    assert!((k - 1.0).abs() < 1e-9, "{k}");
}

#[test]
fn the_polar_stereographic_grids() {
    // Against PROJ: `projection/tests.rs`. Here every longitude round the pole, points back to themselves
    for (code, lon, lat) in [
        (3413, 15.6, 78.2),
        (3995, -150.0, 71.0),
        (3031, 166.67, -77.85),
        (32661, -45.0, 75.0),
        (32761, 30.0, -80.0),
    ] {
        let grid = Conic::from_epsg(code).unwrap();

        assert!(grid.is_polar());

        let back = grid.inverse(grid.forward(lon, lat));

        assert!((back - DVec2::new(lon, lat)).length() < 1e-9, "{code} {back}");
    }
}

#[test]
fn the_cc_zones() {
    let cc49 = Conic::from_epsg(3949).unwrap();
    let o = cc49.forward(3.0, 49.0);

    assert!((o - DVec2::new(1_700_000.0, 8_200_000.0)).length() < 1e-6, "{o}");
    assert!(Conic::from_epsg(3857).is_none());
}
