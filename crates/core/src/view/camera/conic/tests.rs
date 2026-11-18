use super::*;
use crate::view::camera::PlaneFrame;
use isard_geodesy::projection::Projection;

#[test]
fn a_frame_places_points_round_its_center() {
    let l93 = Conic::from_epsg(2154).unwrap();
    let center = super::super::mercator(2.35, 48.85);
    let frame = ConicFrame::new(l93, center, 512.0 * 2f64.powi(15));

    assert!(frame.offset(center).length() < 1e-6);
    // A kilometre east of the center, some 1 km of pixels at this zoom, turned by the meridians' convergence
    let east = super::super::mercator(2.35 + 1.0 / 73.2, 48.85);
    let (e, _, k) = PlaneFrame::Conic(frame).axes(center);
    let d = frame.offset(east);

    assert!((d.normalize() - e).length() < 1e-4, "{d} {e}");
    assert!((d.length() / k - 1000.0).abs() < 20.0, "{}", d.length() / k);
    // Back to Mercator
    assert!((frame.mercator(d) - east).length() < 1e-12);
}

#[test]
fn a_polar_plane_reaches_every_longitude() {
    let grid = Projection::from_epsg(3413).unwrap();
    let l93 = Projection::from_epsg(2154).unwrap();

    assert!(super::super::reaches(&grid, 0.0, 1.0));
    // Lambert-93's fan: France, not the antipodes
    assert!(super::super::reaches(&l93, 0.5, 0.51));
    assert!(!super::super::reaches(&l93, 0.0, 0.01));
}
