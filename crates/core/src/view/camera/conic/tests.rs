use super::*;

#[test]
fn lambert_93_forward_and_back() {
    // Against PROJ, as `data/crs.ts`: `reference.rs`. Here the origin, and points round France back to themselves
    let l93 = Conic::from_epsg(2154).unwrap();
    let o = l93.forward(3.0, 46.5);

    assert!((o - DVec2::new(700_000.0, 6_600_000.0)).length() < 1e-6, "{o}");

    for (lon, lat) in [(2.35, 48.85), (-4.5, 48.4), (7.75, 48.58), (9.4, 42.0)] {
        let back = l93.inverse(l93.forward(lon, lat));

        assert!((back - DVec2::new(lon, lat)).length() < 1e-9, "{back}");
    }
}

#[test]
fn a_frame_places_points_round_its_center() {
    let l93 = Conic::from_epsg(2154).unwrap();
    let center = super::super::mercator(2.35, 48.85);
    let frame = ConicFrame::new(l93, center, 512.0 * 2f64.powi(15));

    assert!(frame.offset(center).length() < 1e-6);
    // A kilometre east of the center, some 1 km of pixels at this zoom, turned by the meridians' convergence
    let east = super::super::mercator(2.35 + 1.0 / 73.2, 48.85);
    let (e, _, k) = frame.axes(center);
    let d = frame.offset(east);

    assert!((d.normalize() - e).length() < 1e-4, "{d} {e}");
    assert!((d.length() / k - 1000.0).abs() < 20.0, "{}", d.length() / k);
    // Back to Mercator
    assert!((frame.mercator(d) - east).length() < 1e-12);
}

#[test]
fn the_polar_stereographic_grids() {
    // Against PROJ, as `data/crs.ts`: `reference.rs`. Here every longitude round the pole, points back to themselves
    for (code, lon, lat) in [
        (3413, 15.6, 78.2),
        (3995, -150.0, 71.0),
        (3031, 166.67, -77.85),
        (32661, -45.0, 75.0),
        (32761, 30.0, -80.0),
    ] {
        let grid = Conic::from_epsg(code).unwrap();

        assert!(grid.is_polar() && grid.reaches(0.0, 1.0));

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
