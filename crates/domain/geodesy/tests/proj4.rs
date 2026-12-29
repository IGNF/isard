//! The proj4 reader against PROJ, through its public API: each definition of `tests/fixtures/proj4.json` (made by
//! `bun scripts/test/proj4-fixture.ts`) read or refused as the fixture says, a definition read naming the built-in
//! CRS it is, and placing its points as PROJ does, with PROJ's meridians' convergence and scale, within the fixture's
//! tolerances. The SDK reads the same file (`packages/typescript/test/geodesy/contracts.test.ts`).

use glam::DVec2;
use isard_geodesy::crs::{Crs, CrsParameters};
use isard_geodesy::proj4;

#[test]
fn each_definition_read_as_proj_places_its_points() {
    let fixture: serde_json::Value =
        serde_json::from_str(include_str!("../../../../tests/fixtures/proj4.json")).unwrap();
    let tolerance = |key: &str| fixture["tolerance"][key].as_f64().unwrap();
    let mut failures: Vec<String> = Vec::new();

    for case in fixture["cases"].as_array().unwrap() {
        let what = case["what"].as_str().unwrap();
        // Through the numbers the SDK's texts module hands the geodesy module and the workers
        let read = proj4::parameters(case["definition"].as_str().unwrap()).map(|parameters| {
            CrsParameters::from_numbers(&parameters.numbers())
                .and_then(CrsParameters::crs)
                .unwrap()
        });
        let crs = match (read, case["read"].as_bool().unwrap()) {
            (Ok(crs), true) => crs,
            (Err(_), false) => continue,
            (read, _) => {
                failures.push(format!("{what}: {read:?}, read {} expected", case["read"]));
                continue;
            }
        };
        let code = case["code"].as_u64().and_then(|code| u32::try_from(code).ok());

        if crs.built_in_code() != code {
            failures.push(format!(
                "{what}: built in as {:?}, {code:?} expected",
                crs.built_in_code()
            ));
        }
        for point in case["points"].as_array().unwrap() {
            let number = |key: &str| point[key].as_f64().unwrap();
            let (lon, lat) = (number("lon"), number("lat"));
            let expected = DVec2::new(number("x"), number("y"));
            let forward = (crs.forward(lon, lat) - expected).length();
            let back = crs.inverse(crs.forward(lon, lat)) - DVec2::new(lon, lat);
            let turn = crs.convergence(lon, lat).to_degrees() - number("convergence");
            let scale = match crs {
                Crs::Projected(projection) => projection.convergence_and_scale(lon, lat).1 - number("scale"),
                // isard gives these two no scale: the fixture's is compared with nothing
                Crs::Geographic | Crs::WebMercator => 0.0,
            };

            // Asked as "is close", so that a result that is not a number fails
            let close = forward <= tolerance("metres")
                && back.length() <= 1e-9
                && turn.abs() <= tolerance("convergence")
                && scale.abs() <= tolerance("scale");

            if !close {
                failures.push(format!(
                    "{what} at {lon}, {lat}: {forward:.4} m forward, {back} back, {turn:e}° of convergence, {scale:e} of scale"
                ));
            }
        }
    }

    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
