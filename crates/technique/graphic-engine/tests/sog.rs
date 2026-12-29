//! SOG files against `PlayCanvas`: the splats its engine reads from the files of `tests/fixtures/sog`, written by its own
//! converter (`scripts/test/sog-fixture.ts` makes both): versions 2 and 3, deflated entries, a null first codebook value.

#![cfg(feature = "sog")]

use isard_graphic_engine::formats::sog;
use serde_json::Value;

/// The path of a fixture
fn fixture(name: &str) -> String {
    format!("{}/../../../tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"))
}

/// The numbers of a JSON array
fn numbers(value: &Value) -> Vec<f64> {
    value
        .as_array()
        .expect("an array")
        .iter()
        .map(|number| number.as_f64().expect("a number"))
        .collect()
}

/// Fails, naming the value, when one of `values` is further than the tolerance (relative above 1) from `expected`
fn assert_near(what: &str, values: &[f32], expected: &[f64], tolerance: f64) {
    assert_eq!(values.len(), expected.len(), "{what}");

    for (&value, &reference) in values.iter().zip(expected) {
        let difference = (f64::from(value) - reference).abs();

        assert!(
            difference <= tolerance * reference.abs().max(1.0),
            "{what}: {value} for {reference}, {difference} apart"
        );
    }
}

#[test]
fn reads_the_splats_playcanvas_reads() {
    let reference: Value =
        serde_json::from_slice(&std::fs::read(fixture("sog.json")).expect("the fixture")).expect("JSON");
    let tolerance = reference["tolerance"].as_f64().expect("a tolerance");

    for case in reference["cases"].as_array().expect("cases") {
        let file = case["file"].as_str().expect("a file");
        let bytes = std::fs::read(fixture(&format!("sog/{file}"))).expect("a SOG file");
        let stored = sog::decode(&bytes).unwrap_or_else(|e| panic!("{file}: {e}"));
        let splats = case["splats"].as_array().expect("splats");

        assert_eq!(stored.centers.len(), splats.len(), "{file}");

        for (index, splat) in splats.iter().enumerate() {
            let what = |property: &str| format!("{file}, splat {index}, {property}");
            let scales: Vec<f64> = numbers(&splat["logScale"]).into_iter().map(f64::exp).collect();
            // isard draws an opacity above 1 (version 3) as 1
            let opacity = splat["opacity"].as_f64().expect("an opacity").min(1.0);

            assert_near(
                &what("center"),
                &stored.centers[index],
                &numbers(&splat["center"]),
                tolerance,
            );
            assert_near(
                &what("rotation"),
                &stored.rotations[index],
                &numbers(&splat["rotation"]),
                tolerance,
            );
            assert_near(&what("scales"), &stored.scales[index], &scales, tolerance);
            assert_near(
                &what("color"),
                &stored.colors[index],
                &numbers(&splat["color"]),
                tolerance,
            );
            assert_near(&what("opacity"), &[stored.opacities[index]], &[opacity], tolerance);
        }
    }
}
