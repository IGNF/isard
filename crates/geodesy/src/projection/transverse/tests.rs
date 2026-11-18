use super::*;
use crate::projection::Ellipsoid;

#[test]
fn utm_forward_and_back() {
    // Against PROJ: `projection/tests.rs`. Here Pointe-à-Pitre (UTM 20 N), Saint-Denis of Réunion (40 S), a zone's
    // edges, back to themselves
    for (code, lon, lat) in [
        (32620, -61.5333, 16.2411),
        (5490, -60.0, 18.0),
        (32740, 55.4504, -20.8789),
        (2975, 54.0, -21.0),
    ] {
        let tm = Transverse::from_epsg(code).unwrap();
        let back = tm.inverse(tm.forward(lon, lat));

        assert!((back - DVec2::new(lon, lat)).length() < 1e-9, "{code} {back}");
    }
    assert!(Transverse::from_epsg(2154).is_none());
}

#[test]
fn its_convergence_and_scale() {
    let tm = Transverse::utm(Ellipsoid::GRS80, 20, false);
    // On the central meridian the grid's north is the north, the scale k0; east of it, the grid's north turned
    // clockwise (the meridians converge towards the pole), the scale larger
    let (on, k) = tm.convergence_and_scale(-63.0, 16.0);

    assert!(on.abs() < 1e-9 && (k - 0.9996).abs() < 1e-6, "{on} {k}");

    let (east, k) = tm.convergence_and_scale(-61.0, 16.0);

    assert!(east > 0.0 && k > 0.9996, "{east} {k}");
}
