//! The clipping volume's handles against recorded ones: what they draw and what a drag of each changes, for a box, a
//! cylinder and a polygon (`tests/fixtures/clip-handles.json`, which says the screen it was recorded on).

use glam::DVec2;
use isard_analysis::visibility::clip::ClipVolume;
use isard_analysis::visibility::clip::handles::{Drag, Ground};
use serde_json::Value;

const METRE: f64 = 111_319.49;
const GROUND: Ground = Ground {
    radius: 6_378_137.0,
    relief: 38.0,
    sea: 0.0,
};

fn project(lon: f64, lat: f64, height: f64) -> Option<[f64; 2]> {
    let north = (lat - 48.85) * METRE;
    let depth = 1.0 + north * 1e-3;

    (depth >= 0.95).then(|| [400.0 + (lon - 2.35) * METRE / depth, 300.0 - (north + height) / depth])
}

fn unproject([x, y]: [f64; 2]) -> Option<DVec2> {
    (y >= 250.0).then(|| DVec2::new(2.35 + (x - 400.0) / METRE, 48.85 + (300.0 - y) / METRE))
}

fn pair(value: &Value) -> [f64; 2] {
    serde_json::from_value(value.clone()).expect("two numbers")
}

/// `found` is `expected`, its numbers within `tolerance`
fn same(found: &Value, expected: &Value, tolerance: f64) -> bool {
    match (found, expected) {
        (Value::Number(a), Value::Number(b)) => {
            (a.as_f64().unwrap_or(f64::NAN) - b.as_f64().unwrap_or(f64::NAN)).abs() <= tolerance
        }
        (Value::Array(a), Value::Array(b)) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b, tolerance)),
        _ => found == expected,
    }
}

#[test]
fn the_handles_stand_and_drag_as_recorded() {
    let fixture: Value =
        serde_json::from_str(include_str!("../../../../tests/fixtures/clip-handles.json")).expect("the fixture");
    let tolerance = fixture["tolerance"].as_f64().expect("a tolerance");

    for case in fixture["cases"].as_array().expect("cases") {
        let json = &case["volume"];
        let volume = ClipVolume::from_json(&json.to_string()).expect("a volume");
        let numbers = volume.handles_on_screen(GROUND, project);
        let lines = case["lines"].as_array().expect("lines");
        let handles = case["handles"].as_array().expect("handles");
        let (edges, discs) = numbers[1..].split_at(4 * lines.len());

        assert_eq!(numbers[0] as usize, lines.len(), "{json}");
        assert_eq!(discs.len(), 3 * handles.len(), "{json}");
        for (found, expected) in edges.chunks(4).zip(lines).chain(discs.chunks(3).zip(handles)) {
            if expected.is_null() {
                assert!(found[0].is_nan(), "{json}: {found:?} seen");
            } else {
                assert!(
                    same(&Value::from(found), expected, tolerance),
                    "{json}: {found:?}, not {expected}"
                );
            }
        }

        for drag in case["drags"].as_array().expect("drags") {
            let (start, now) = (pair(&drag["start"]), pair(&drag["now"]));
            let index = drag["handle"].as_u64().expect("a handle") as usize;
            let pointer = Drag {
                start: start.into(),
                now: now.into(),
                ground: unproject(start).zip(unproject(now)),
            };
            let changed = volume.dragged(index, pointer, GROUND, project);
            let expected = &drag["changed"];

            let Some(changed) = changed else {
                assert!(expected.is_null(), "{json}, {drag}: nothing changed");
                continue;
            };
            let changed = serde_json::to_value(changed).expect("JSON");

            // The fields the drag left as they were (a drag across the handle's direction) are told again
            for (field, value) in changed.as_object().expect("an object") {
                let expected = expected.get(field).unwrap_or(&json[field]);
                let expected = if expected.is_null() {
                    &Value::from(0.0)
                } else {
                    expected
                };

                // Degrees are held to a tenth of a millimetre
                let within = if ["position", "polygon"].contains(&field.as_str()) {
                    1e-9
                } else {
                    tolerance
                };

                assert!(
                    same(value, expected, within),
                    "{json}, {drag}: {field} {value}, not {expected}"
                );
            }
            for field in expected.as_object().into_iter().flat_map(|fields| fields.keys()) {
                assert!(changed.get(field).is_some(), "{json}, {drag}: {field} unchanged");
            }
        }
    }
}
