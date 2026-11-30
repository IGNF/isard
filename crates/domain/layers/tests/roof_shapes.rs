//! The roof shapes of OpenStreetMap's `roof:shape` against `tests/fixtures/roof-shapes.json`, the table the SDK's
//! TypeScript copy (`packages/typescript/src/city/roofs.ts`, until the city and feature layers slices) is held to too.

use isard_layers::city::extrusion::RoofShape;
use isard_layers::city::roof_shape;
use serde_json::Value as Json;

#[test]
fn the_roof_shapes_are_the_shared_table_s() {
    let path = format!(
        "{}/../../../tests/fixtures/roof-shapes.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let fixture: Json = serde_json::from_str(&std::fs::read_to_string(path).expect("fixture")).expect("JSON");

    for (shape, number) in fixture["shapes"].as_object().expect("shapes") {
        assert_eq!(
            roof_shape(shape).map(RoofShape::number).map(u64::from),
            number.as_u64(),
            "{shape}"
        );
    }
}
