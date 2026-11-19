use super::*;

#[test]
fn names_to_codes() {
    for (name, code) in [
        ("EPSG:2154", Some(2154)),
        (" epsg:3949 ", Some(3949)),
        ("urn:ogc:def:crs:EPSG::2154", Some(2154)),
        ("urn:ogc:def:crs:EPSG:6.3:32631", Some(32631)),
        ("http://www.opengis.net/def/crs/EPSG/0/5490", Some(5490)),
        ("CRS:84", Some(4326)),
        ("urn:ogc:def:crs:OGC:1.3:CRS84", Some(4326)),
        ("IGNF:LAMB93", Some(2154)),
        ("EPSG:900913", Some(3857)),
        ("EPSG2154", None),
        ("IGNF:LAMBE", None),
        ("EPSG:", None),
        ("EPSG:foo:2154", None),
        ("EPSG:2154x", None),
        ("EPSG/0/2154", Some(2154)),
    ] {
        assert_eq!(epsg_code(name), code, "{name}");
    }
}

#[test]
fn built_in_and_back() {
    for (code, lon, lat) in [
        (4326, 2.35, 48.85),
        (3857, 2.35, 48.85),
        (2154, 2.35, 48.85),
        (2975, 55.45, -20.88),
    ] {
        let crs = Crs::from_epsg(code).unwrap();
        let back = crs.inverse(crs.forward(lon, lat));

        assert!((back - DVec2::new(lon, lat)).length() < 1e-9, "{code} {back}");
    }

    // Web Mercator's metres: the antimeridian half the world's width
    let x = Crs::WebMercator.forward(180.0, 0.0).x;

    assert!((x - PI * WEB_MERCATOR_RADIUS).abs() < 1e-6, "{x}");
    assert!(Crs::from_name("EPSG:27572").is_none());
    assert!(Crs::from_name("CRS:84").unwrap().is_geographic());
    assert_eq!(Crs::Geographic.convergence(10.0, 45.0), 0.0);
}
