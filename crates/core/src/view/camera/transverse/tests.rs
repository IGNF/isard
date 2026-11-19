use super::*;
use crate::view::camera::PlaneFrame;

#[test]
fn the_series_places_points_as_the_projection_does() {
    let tm = Transverse::from_epsg(5490).unwrap();
    // Guadeloupe, zoom 14 and zoom 8
    let center = super::super::mercator(-61.53, 16.24);

    for (zoom, reach) in [(14, 0.02), (8, 0.6)] {
        let frame = TransverseFrame::new(tm, center, 512.0 * 2f64.powi(zoom));

        assert!(frame.offset(center).length() < 1e-6);
        for (dlon, dlat) in [(reach, 0.0), (0.0, reach), (-reach, reach / 2.0)] {
            let m = super::super::mercator(-61.53 + dlon, 16.24 + dlat);
            let (exact, summed) = (frame.offset(m), frame.summed(m));

            // Within a tenth of a pixel
            assert!((exact - summed).length() < 0.1, "zoom {zoom}: {exact} {summed}");
            assert!((frame.mercator(exact) - m).length() < 1e-12);
        }
    }
}

#[test]
fn its_axes_follow_the_grid() {
    let tm = Transverse::utm(isard_geodesy::projection::Ellipsoid::GRS80, 20, false);
    // On the central meridian the grid's north is the north; east of it, turned anticlockwise (the meridians
    // converge towards the pole): the east tilts north on the plane
    let frame = PlaneFrame::Transverse(TransverseFrame::new(
        tm,
        super::super::mercator(-63.0, 16.0),
        512.0 * 2f64.powi(14),
    ));
    let (east, north, k) = frame.axes(super::super::mercator(-63.0, 16.0));

    assert!((east - DVec2::X).length() < 1e-9 && (north - DVec2::NEG_Y).length() < 1e-9);
    assert!((k / frame.pixels_per_metre() - 0.9996).abs() < 1e-6, "{k}");

    let (east, _, k) = frame.axes(super::super::mercator(-61.0, 16.0));

    assert!(east.y < 0.0, "{east}");
    assert!(k / frame.pixels_per_metre() > 0.9996);
}
