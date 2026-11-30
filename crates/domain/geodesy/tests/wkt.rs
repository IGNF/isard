//! A `.prj`'s CRS against `tests/fixtures/wkt.json` (made by `scripts/test/wkt-fixture.ts`), which the SDK's tests read
//! too: each CRS's WKT as PROJ writes it (GDAL's WKT1, ESRI's, WKT2, with and without its codes) read as the fixture
//! says, latitude first where its axes say so, and a projection made from its parameters placing its point where PROJ
//! places it, within the fixture's tolerance.

use isard_geodesy::file_crs::{WktCrs, read_prj};

#[test]
fn each_wkt_read_and_its_projection_as_proj_places_it() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!("../../../../tests/fixtures/wkt.json")).unwrap();
    let tolerance = fixture["tolerance"].as_f64().unwrap();
    let failures: Vec<String> = fixture["cases"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|c| {
            let what = c["what"].as_str().unwrap();
            let text = c["wkt"].as_str().unwrap();
            let prj = read_prj(text);
            let read = prj.crs;
            let expected = c["read"].as_str();
            let ok = match (read, expected) {
                (None, None) => true,
                (Some(WktCrs::Epsg(code)), Some(name)) => name == format!("EPSG:{code}"),
                (Some(WktCrs::Projection(parameters)), Some("projection")) => {
                    let number = |key: &str| c[key].as_f64().unwrap();
                    let xy = parameters.projection().forward(number("lon"), number("lat"));

                    (xy.x - number("x")).hypot(xy.y - number("y")) < tolerance
                }
                _ => false,
            };
            let axes = prj.latitude_first == c["latitudeFirst"].as_bool().unwrap();

            (!ok || !axes).then(|| format!("{what}: {read:?}, {expected:?} expected"))
        })
        .collect();

    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
