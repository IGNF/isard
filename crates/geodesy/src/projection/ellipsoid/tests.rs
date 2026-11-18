use super::*;

#[test]
fn the_ellipsoids() {
    // GRS 80's first eccentricity, as the IGN gives it
    assert!((Ellipsoid::GRS80.e - 0.081_819_191_042_815_8).abs() < 1e-16);
    assert!((Ellipsoid::WGS84.e - 0.081_819_190_842_621_5).abs() < 1e-16);
    assert_eq!(Ellipsoid::new(6_371_000.0, 0.0).e.to_bits(), 0);
}

#[test]
fn isometric_and_back() {
    for ellipsoid in [
        Ellipsoid::GRS80,
        Ellipsoid::WGS84,
        Ellipsoid::new(6_378_388.0, 1.0 / 297.0),
    ] {
        for deg in [-89.999, -60.0, -12.5, 0.0, 1e-9, 33.3, 46.5, 80.0, 89.9999] {
            let lat = f64::to_radians(deg);
            let back = ellipsoid.from_isometric(ellipsoid.isometric(lat));

            assert!((back - lat).abs() < 1e-14, "{deg}: {}", back.to_degrees());
        }
    }
    assert_eq!(Ellipsoid::GRS80.from_isometric(f64::INFINITY), PI / 2.0);
    assert_eq!(Ellipsoid::GRS80.from_isometric(-1e4), -PI / 2.0);
}

#[test]
fn angles_wrapped() {
    assert!((wrap(3.0 * PI / 2.0) + PI / 2.0).abs() < 1e-15);
    assert!((wrap(-0.25) + 0.25).abs() < 1e-15);
}
