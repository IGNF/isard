//! What changes from one map description to the next as `packages/typescript/src/map/description-state.ts` decided it
//! (`data/description-changes.json`): each case's changes computed again and compared with what was recorded

use isard_map::map::description::{Changes, Key, Shape, Value, changes};
use serde_json::json;

/// A description read from JSON: a value the page cannot write as JSON (a function) is written `{ "$identity": n }`,
/// the same `n` for the same object
#[derive(Clone, Copy)]
struct Json<'a>(&'a serde_json::Value);

impl Value for Json<'_> {
    fn field(&self, name: &str) -> Option<Self> {
        self.0.get(name).map(Json)
    }

    fn shape(&self) -> Shape<Self> {
        match self.0 {
            serde_json::Value::Array(items) => Shape::List(items.iter().map(Json).collect()),
            serde_json::Value::Object(fields) => {
                Shape::Object(fields.iter().map(|(name, value)| (name.clone(), Json(value))).collect())
            }
            _ => Shape::Other,
        }
    }

    fn identical(&self, other: &Self) -> bool {
        self.0 == other.0
    }

    fn text(&self) -> Option<String> {
        match self.0 {
            serde_json::Value::String(text) => Some(text.clone()),
            serde_json::Value::Number(number) => Some(number.to_string()),
            _ => None,
        }
    }
}

/// The changes written as the fixture writes them
fn recorded(found: &Changes) -> serde_json::Value {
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
    let path = format!("{}/data/description-changes.json", env!("CARGO_MANIFEST_DIR"));
    let fixture: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();

    for case in fixture["cases"].as_array().unwrap() {
        let found = changes(&Json(&case["prev"]), &Json(&case["next"]), &Json(&case["camera"]));

        assert_eq!(recorded(&found), case["changes"], "{}", case["name"]);
    }
}

#[test]
fn layers_without_an_id_are_found_by_their_type_and_place() {
    let previous =
        json!({ "layers": [{ "type": "raster" }, { "type": "lines", "id": "roads" }, { "type": "raster" }] });
    let next = json!({ "layers": [{ "type": "raster", "opacity": 0.5 }, { "type": "raster" }] });
    let found = changes(&Json(&previous), &Json(&next), &Json(&json!({})));

    assert_eq!(found.layers[0].previous, Some(0));
    assert_eq!(found.layers[1].previous, Some(2));
    assert_eq!(found.removed, [1]);
}

#[test]
fn a_camera_key_left_out_does_not_move_the_camera() {
    let camera = json!({ "center": [0.0, 0.0], "zoom": 3.0, "pitch": 0.0, "bearing": 0.0 });
    let found = changes(&Json(&json!({})), &Json(&json!({ "zoom": 5.0 })), &Json(&camera));

    assert_eq!(found.camera, [Key::Zoom]);
}

#[test]
fn a_layer_whose_data_alone_changed_is_left_to_the_page() {
    let previous = json!({ "layers": [{ "type": "fills", "data": { "$identity": 1 }, "color": "red" }] });
    let next = json!({ "layers": [{ "type": "fills", "data": { "$identity": 2 }, "color": "red" }] });
    let found = changes(&Json(&previous), &Json(&next), &Json(&json!({})));

    assert!(found.layers[0].same);
}
