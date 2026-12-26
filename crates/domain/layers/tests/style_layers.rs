//! The labels' style made from a basemap's style against what the page makes of it (`tests/fixtures/style-layers.json`,
//! recorded by the SDK's `style-layers.test.ts`)

use isard_layers::maplibre_style::json::Json;
use isard_layers::maplibre_style::load::LoadedStyle;
use isard_layers::maplibre_style::sprites::{Sheet, Sprite};
use isard_layers::vector_tiles::layer::VectorTileLayer;

fn fixture() -> Json {
    let path = format!(
        "{}/../../../tests/fixtures/style-layers.json",
        env!("CARGO_MANIFEST_DIR")
    );

    Json::parse(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn the_labels_style_is_the_page_s() {
    let fixture = fixture();
    let cases = fixture.get("labels").and_then(Json::as_array).unwrap();

    assert_eq!(cases.len(), 7);
    for case in cases {
        let name = case.get("name").and_then(Json::as_str).unwrap();
        let expected = case.get("labels").unwrap();
        let loaded = LoadedStyle {
            style: case.get("style").unwrap().clone(),
            source: "planet".to_owned(),
            tiles: "https://t/{z}/{x}/{y}.pbf".to_owned(),
            max_zoom: 14,
            rasters: Vec::new(),
        };
        let keep = |layer: &Json| match case.get("keep").and_then(Json::as_array) {
            Some(ids) => ids
                .iter()
                .any(|id| id.as_str() == layer.get("id").and_then(Json::as_str)),
            None => true,
        };
        let sprites: Vec<Sprite> = expected
            .get("sprites")
            .and_then(Json::as_array)
            .unwrap()
            .iter()
            .map(|sprite| Sprite {
                id: sprite.get("id").and_then(Json::as_str).unwrap().to_owned(),
                index: sprite.get("index").unwrap().clone(),
                sheet: Sheet {
                    width: 1,
                    height: 1,
                    rgba: vec![0; 4],
                },
            })
            .collect();
        let roofs = matches!(case.get("roofs"), Some(Json::Bool(true)));
        let labels = Json::parse(&VectorTileLayer::labels_of_style(&loaded, keep, &sprites, roofs)).unwrap();

        for key in ["glyphs", "layers", "sprites", "roofs"] {
            assert_eq!(
                labels.get(key).map(Json::to_string),
                expected.get(key).map(Json::to_string),
                "{name}: {key}"
            );
        }
    }
}
