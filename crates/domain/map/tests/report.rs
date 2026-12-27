//! The reading of a map's report against recordings the former TypeScript analysis read
//! (`tests/fixtures/map-report.json`).

use isard_map::report::Recording;
use serde_json::Value;

/// `found` as `expected`, the numbers to a billionth: an integer and its float are the same in the page's JSON
fn same(found: &Value, expected: &Value) -> bool {
    match (found, expected) {
        (Value::Number(a), Value::Number(b)) => {
            (a.as_f64().unwrap_or(f64::NAN) - b.as_f64().unwrap_or(f64::NAN)).abs() < 1e-9
        }
        (Value::Array(a), Value::Array(b)) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b)),
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len() && b.iter().all(|(key, b)| a.get(key).is_some_and(|a| same(a, b)))
        }
        _ => found == expected,
    }
}

#[test]
fn a_recording_is_read_as_the_former_typescript_did() {
    let fixture: Value =
        serde_json::from_str(include_str!("../../../../tests/fixtures/map-report.json")).expect("the fixture");

    for (k, case) in fixture["cases"].as_array().expect("cases").iter().enumerate() {
        let recording = Recording::from_json(&case["recording"].to_string()).expect("a recording");
        let analysis = serde_json::to_value(recording.analyse()).expect("JSON");

        for key in ["frames", "gpu", "longTasks", "requests", "layers", "causes", "limit"] {
            let (found, expected) = (&analysis[key], &case["analysis"][key]);

            assert!(same(found, expected), "case {k}, {key}: {found}\ninstead of {expected}");
        }
    }
}
