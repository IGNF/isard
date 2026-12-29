//! The feature layers' data read in Rust against what the former TypeScript gave the engine
//! (`tests/fixtures/feature-layers.json`, recorded by `packages/typescript/test/data/feature-layers.test.ts` on
//! `data/columns.ts`): each case's GeoJSON read from its bytes (`feature_layers::read::geojson`) must give the same
//! positions in Mercator, heights and offsets as the arrays of its `addCircles`, `addLines` or `addFills`.

use isard_data::features::{Features, Kind};
use isard_layers::feature_layers::read;
use serde_json::Value as Json;

fn fixture() -> Json {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../tests/fixtures/feature-layers.json"
    );

    serde_json::from_str(&std::fs::read_to_string(path).expect("the fixture")).expect("JSON")
}

/// A list of numbers, NaN written as null
fn numbers(value: &Json) -> Vec<f64> {
    value
        .as_array()
        .expect("a list")
        .iter()
        .map(|v| v.as_f64().unwrap_or(f64::NAN))
        .collect()
}

/// The feature of each part, from the outermost offsets (the engine's `feature` arrays)
fn feature_of_parts(offsets: &[u32]) -> Vec<f64> {
    offsets
        .windows(2)
        .enumerate()
        .flat_map(|(feature, ends)| std::iter::repeat_n(feature as f64, (ends[1] - ends[0]) as usize))
        .collect()
}

fn as_numbers(values: &[u32]) -> Vec<f64> {
    values.iter().map(|&v| f64::from(v)).collect()
}

fn assert_close(case: &str, what: &str, got: &[f64], want: &[f64], tolerance: f64) {
    assert_eq!(got.len(), want.len(), "{case}: {what}'s length");
    for (i, (g, w)) in got.iter().zip(want).enumerate() {
        assert!(
            (g - w).abs() <= tolerance || (g.is_nan() && w.is_nan()),
            "{case}: {what}[{i}] {g} ≠ {w}"
        );
    }
}

/// The arguments of a layer's engine call made from its columns, as `data/features.ts` made them
fn engine_arrays(features: &Features, layer: &str, options: &Json) -> Vec<Vec<f64>> {
    let geometry = &features.geometry;
    let offsets = &geometry.offsets;
    let count = vec![geometry.features() as f64];

    match layer {
        "circles" => vec![geometry.positions.clone(), feature_of_parts(&offsets[0]), count],
        "lines" => {
            let mut arrays = vec![
                geometry.positions.clone(),
                as_numbers(&offsets[1]),
                feature_of_parts(&offsets[0]),
                count,
            ];

            if options.get("altitudeReference").is_some() {
                arrays.push(
                    geometry
                        .heights
                        .clone()
                        .unwrap_or_else(|| vec![0.0; geometry.positions()]),
                );
            }
            arrays
        }
        _ => vec![
            geometry.positions.clone(),
            as_numbers(&offsets[2]),
            as_numbers(&offsets[1]),
            feature_of_parts(&offsets[0]),
            count,
        ],
    }
}

#[test]
fn geojson_read_in_rust_gives_the_engine_the_same_arrays() {
    let fixture = fixture();
    let tolerance = fixture["tolerance"]["mercator"].as_f64().expect("a tolerance");

    for case in fixture["cases"].as_array().expect("cases") {
        let name = case["name"].as_str().expect("a name");
        let layer = case["layer"].as_str().expect("a layer");
        let (kind, call) = match layer {
            "circles" => (Kind::Points, "addCircles"),
            "lines" => (Kind::Lines, "addLines"),
            _ => (Kind::Polygons, "addFills"),
        };
        let bytes = serde_json::to_vec(&case["options"]["data"]).expect("GeoJSON");
        let features = read::geojson(&bytes, kind).expect(name);
        // The arrays and the count alone: a line's heights and what they are over are null where it lies on the ground,
        // and what they are over is a name ("sea")
        let want: Vec<&Json> = case["engine"][call]
            .as_array()
            .expect("the engine call")
            .iter()
            .filter(|argument| argument.is_array() || argument.is_number())
            .collect();
        let got = engine_arrays(&features, layer, &case["options"]);

        assert_eq!(got.len(), want.len(), "{name}: the arrays of {call}");
        for (k, array) in got.iter().enumerate() {
            let expected = match want[k] {
                Json::Number(n) => vec![n.as_f64().expect("a number")],
                list => numbers(list),
            };

            assert_close(name, &format!("{call}[{k}]"), array, &expected, tolerance);
        }
    }
}
