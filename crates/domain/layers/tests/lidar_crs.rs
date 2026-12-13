//! The CRS of the fixtures' LAS files read from their WKT (`isard_geodesy::file_crs`): IGN's `LiDAR HD`, a compound CRS in
//! feet

use isard_geodesy::file_crs::{FileCrs, geoid_by_default, read};

/// The WKT of a fixture's LAS header (from `start` to its NUL)
fn wkt(header: &[u8], start: &str) -> String {
    let text: String = header.iter().map(|&b| char::from(b)).collect();
    let from = text.find(start).expect("a WKT");
    let end = text[from..].find('\0').map_or(text.len(), |i| from + i);

    text[from..end].to_owned()
}

#[test]
fn lidar_hd_is_lambert_93_in_metres_on_the_geoid() {
    let paris = wkt(include_bytes!("../data/lidar/paris_header.bin"), "PROJCS");
    let crs = read(&paris);

    assert_eq!(
        crs,
        FileCrs {
            code: Some(2154),
            vertical_scale: Some(1.0)
        }
    );
    assert!(geoid_by_default(crs.code, Some(&paris)));
}

#[test]
fn a_compound_crs_in_feet_its_code_projected() {
    let autzen = wkt(include_bytes!("../data/lidar/autzen_header.bin"), "COMPD_CS");
    let crs = read(&autzen);

    assert_eq!(crs.code, Some(2992));
    assert!((crs.vertical_scale.expect("a vertical unit") - 0.304_800_609_601_219).abs() < 1e-15);
    assert!(!geoid_by_default(crs.code, Some(&autzen)));
}
