//! What changes from one map description to the next as `packages/typescript/src/map/description-state.ts` decided it
//! (`tests/fixtures/description-changes.json`): each case's changes computed again and compared with what was recorded

use isard_map::map::description::{Changes, changes};
use serde_json::{Value, json};

/// The changes written as the fixture writes them
fn recorded(found: &Changes) -> Value {
    json!({
        "scene": found.scene.iter().map(|key| key.name()).collect::<Vec<_>>(),
        "camera": found.camera.iter().map(|key| key.name()).collect::<Vec<_>>(),
        "controls": found.controls,
        "layers": found.layers.iter().map(|layer| json!({
            "from": layer.previous.map_or(-1, |index| index as i64),
            "same": layer.same,
        })).collect::<Vec<_>>(),
        "removed": found.removed,
    })
}

#[test]
fn each_case_changes_what_was_recorded() {
    let path = format!(
        "{}/../../../tests/fixtures/description-changes.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let fixture: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();

    for case in fixture["cases"].as_array().unwrap() {
        let found = changes(&case["prev"], &case["next"], &case["camera"]);

        assert_eq!(recorded(&found), case["changes"], "{}", case["name"]);
    }
}
