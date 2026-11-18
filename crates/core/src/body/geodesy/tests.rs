use super::*;

#[test]
fn round_trip() {
    for (lon, lat, h) in [
        (2.424_573, 48.845_726, 65.0),
        (3.06, 50.63, 20.0),
        (-120.0, -33.0, 4000.0),
        (0.0, 89.9, 0.0),
    ] {
        let back = from_ecef(to_ecef(lon, lat, h));

        assert!((back.x - lon).abs() < 1e-9 && (back.y - lat).abs() < 1e-9, "{back}");
        assert!((back.z - h).abs() < 1e-4, "{back}");
    }
}

#[test]
fn lille_rtc_center_is_on_the_ground() {
    // RTC_CENTER of a tile of the Lille photomesh
    let g = from_ecef(DVec3::new(4_056_896.270_481, 202_047.449_822, 4_900_910.163_548));

    assert!(
        (g.x - 2.85).abs() < 0.1 && (g.y - 50.55).abs() < 0.1 && g.z.abs() < 2000.0,
        "{g}"
    );
}

#[test]
fn up_is_the_ellipsoid_normal() {
    let [east, north, up] = enu(3.06, 50.63);
    let p = to_ecef(3.06, 50.63, 0.0);
    let q = to_ecef(3.06, 50.63, 100.0);

    assert!(((q - p).normalize() - up).length() < 1e-9);
    assert!(east.dot(north).abs() < 1e-12 && east.dot(up).abs() < 1e-12);
}

#[test]
fn the_earth_is_wgs84() {
    assert_eq!(Body::default(), Body::EARTH);
    assert_eq!(Body::EARTH.radius, 6_378_137.0);
    assert!(Body::EARTH.is_earth() && !Body::MOON.is_earth() && !Body::MARS.is_earth());

    let regional = Body {
        relief: (-10.0, 1000.0),
        ..Body::EARTH
    };

    assert!(regional.is_earth());
    assert_eq!(Body::EARTH.to_ecef(3.06, 50.63, 20.0), to_ecef(3.06, 50.63, 20.0));

    // The pole: the semi-minor axis
    let pole = Body::EARTH.to_ecef(0.0, 90.0, 0.0);

    assert!((pole.z - 6_356_752.314_245).abs() < 1e-3, "{pole}");
    assert!((Body::EARTH.circumference() - 40_075_016.686).abs() < 1e-3);
    // The bounds of EPSG:3857, to the last bit
    assert_eq!(Body::EARTH.half_world(), 20_037_508.342_789_244);
    assert_eq!(Body::EARTH.relief_scale(), 1.0);
}

#[test]
fn relief_follows_the_body() {
    // The Moon and Mars: some 20 to 30 km of relief, 8 and 6 times the Earth's for their size
    for (body, deepest, highest, scale) in [
        (Body::MOON, -9126.0, 10_767.0, 7.85),
        (Body::MARS, -8201.0, 21_241.0, 5.95),
    ] {
        assert!(body.relief.0 < deepest && body.relief.1 > highest, "{body:?}");
        assert!((body.relief_scale() - scale).abs() < 0.1, "{}", body.relief_scale());
    }
    assert!((Body::MOON.half_world() * 2.0 - Body::MOON.circumference()).abs() < 1e-6);
}

#[test]
fn the_moon_is_a_sphere() {
    let moon = Body::MOON;

    for (lon, lat, h) in [
        (23.473, 0.674, 0.0),
        (-3.6, 26.1, 500.0),
        (180.0, -89.9, -2000.0),
        (0.0, 90.0, 0.0),
    ] {
        let p = moon.to_ecef(lon, lat, h);

        assert!((p.length() - (1_737_400.0 + h)).abs() < 1e-6, "{p}");

        let back = moon.from_ecef(p);

        assert!((back.y - lat).abs() < 1e-9 && (back.z - h).abs() < 1e-6, "{back}");

        if lat.abs() < 90.0 {
            assert!(
                ((back.x - lon + 540.0).rem_euclid(360.0) - 180.0).abs() < 1e-9,
                "{back}"
            );
        }
    }
    assert!((moon.circumference() - 10_916_406.152).abs() < 1e-3);
}

#[test]
fn mars_latitudes_are_planetocentric() {
    let mars = Body::MARS;

    assert_eq!(mars.radius, 3_396_190.0);
    assert!((mars.circumference() - 21_338_891.108).abs() < 1e-3);

    // Gale crater: on the sphere, the latitude is the angle from the equatorial plane seen from the center
    let (lon, lat) = (137.44_f64, -4.59_f64);
    let p = mars.to_ecef(lon, lat, -4500.0);

    assert!((p.z.atan2(p.x.hypot(p.y)).to_degrees() - lat).abs() < 1e-12, "{p}");
    assert!((p.length() - (3_396_190.0 - 4500.0)).abs() < 1e-6, "{p}");

    let back = mars.from_ecef(p);

    assert!((back.x - lon).abs() < 1e-9 && (back.y - lat).abs() < 1e-9 && (back.z + 4500.0).abs() < 1e-6);
}
