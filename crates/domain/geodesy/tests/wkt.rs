//! A `.prj`'s CRS against `tests/fixtures/wkt.json`, which the SDK's tests read too: each CRS's WKT as PROJ writes it
//! (GDAL's WKT1, ESRI's, WKT2, with and without its codes) read as recorded, and a projection made from its parameters
//! placing its point within a millimetre of where PROJ places it.

use isard_geodesy::file_crs::{WktCrs, crs_of_wkt};

#[test]
fn each_wkt_read_and_its_projection_as_proj_places_it() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!("../../../../tests/fixtures/wkt.json")).unwrap();
    let failures: Vec<String> = fixture["cases"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|c| {
            let what = c["what"].as_str().unwrap();
            let read = crs_of_wkt(c["wkt"].as_str().unwrap());
            let expected = c["read"].as_str();
            let ok = match (read, expected) {
                (None, None) | (Some(WktCrs::LatitudeFirst), Some("latitude-first")) => true,
                (Some(WktCrs::Epsg(code)), Some(name)) => name == format!("EPSG:{code}"),
                (Some(WktCrs::Projection(projection)), Some("projection")) => {
                    let number = |key: &str| c[key].as_f64().unwrap();
                    let xy = projection.forward(number("lon"), number("lat"));

                    (xy.x - number("x")).hypot(xy.y - number("y")) < 1e-3
                }
                _ => false,
            };

            (!ok).then(|| format!("{what}: {read:?}, {expected:?} expected"))
        })
        .collect();

    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
