//! The reading of a map's report against recordings and the readings isard gave of them then
//! (`tests/fixtures/map-report.json`).

use isard_map::report::Recording;
use serde_json::{Value, json};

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
fn a_recording_is_read_as_the_reference_has_it() {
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

#[test]
fn the_slowest_of_the_slow_servers_is_the_one_the_map_waits_on() {
    let fast_then_slow = [("a.example", 1200.0), ("b.example", 4000.0), ("c.example", 900.0)];
    let requests: Vec<Value> = fast_then_slow
        .iter()
        .flat_map(|&(host, ms)| {
            (0..5).map(move |k| {
                json!({ "host": host, "url": format!("https://{host}/{k}.png"), "ms": ms, "bytes": 1000, "status": 200 })
            })
        })
        .collect();
    let recording = json!({
        "frames": [], "gpu": [], "requests": requests, "layers": [], "memory": { "budget": 0, "held": 0 }
    });
    let analysis = Recording::from_json(&recording.to_string())
        .expect("a recording")
        .analyse();
    let limit = serde_json::to_value(analysis).expect("JSON")["limit"]["message"].to_string();

    assert!(limit.contains("b.example"), "{limit}");
}

/// The analysis of a recording without frames, its `gpu`, `layers` and nothing else given, as the page reads it
fn analysis(gpu: &Value, layers: &Value) -> Value {
    let recording = json!({
        "frames": [], "gpu": gpu, "requests": [], "layers": layers, "memory": { "budget": 0, "held": 0 }
    });

    serde_json::to_value(
        Recording::from_json(&recording.to_string())
            .expect("a recording")
            .analyse(),
    )
    .expect("JSON")
}

#[test]
fn a_part_of_a_layer_no_longer_recorded_keeps_its_place() {
    let gpu =
        json!([{ "parts": [{ "part": "layer", "layer": 1, "ms": 9 }, { "part": "layer", "layer": 0, "ms": 5 }] }]);
    let found = analysis(&gpu, &json!([{ "id": 7, "kind": "lines" }]));

    assert_eq!(found["gpu"]["parts"][0]["layer"], 1);
    assert_eq!(found["layers"], json!([{ "gpuMs": 5.0 }]));
}

#[test]
fn a_layer_s_cause_names_its_id_and_gives_its_place() {
    let gpu = json!([{ "parts": [{ "part": "layer", "layer": 1, "ms": 9 }] }]);
    let layers = json!([{ "id": 7, "kind": "lines" }, { "id": 9, "kind": "raster", "tilesWaiting": 61 }]);
    let causes = analysis(&gpu, &layers)["causes"].clone();
    let causes = causes.as_array().expect("causes");

    assert_eq!(causes.len(), 2);
    for cause in causes {
        assert_eq!(cause["layer"], 1, "{cause}");
        assert!(
            cause["message"].as_str().is_some_and(|m| m.contains("layer 9 ")),
            "{cause}"
        );
    }
}

#[test]
fn a_recording_without_a_request_counts_zero_bytes() {
    let bytes = analysis(&json!([]), &json!([]))["requests"]["bytes"]
        .as_f64()
        .expect("a number");

    assert!(bytes.to_bits() == 0, "{bytes}");
}
