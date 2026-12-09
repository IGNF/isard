//! `layers::city::ifc` against the TypeScript reader it replaced, as `scripts/test/ifc-fixture.ts` recorded it (web-ifc
//! 0.0.78): where each model stands (`tests/fixtures/ifc-place.json`: the example files' placings and some written
//! for it), the storeys, elements and properties of the files in `data/ifc/` and the storey meshes of a few parts
//! (`tests/fixtures/ifc-model.json`; every example file with `ISARD_IFC_FILES=<their folder>`).

use isard_data::features::PropertyValue;
use isard_layers::city::ifc::{self, Document, Part, PlacedBy, Placing, group_by_color};
use serde_json::Value;

fn fixture(name: &str) -> Value {
    let path = format!("{}/../../../tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));

    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn numbers<const N: usize>(value: &Value) -> Option<[f64; N]> {
    let list: Vec<f64> = value.as_array()?.iter().filter_map(Value::as_f64).collect();

    list.try_into().ok()
}

fn placing(value: &Value) -> Placing {
    Placing {
        shift: numbers(&value["shift"]).unwrap(),
        unit: value["unit"].as_f64().unwrap(),
        map: numbers(&value["map"]),
        crs: value["crs"].as_str().map(str::to_owned),
        site: numbers(&value["site"]),
        north: numbers(&value["north"]),
    }
}

#[test]
fn each_model_stands_where_the_old_reader_put_it() {
    let fixture = fixture("ifc-place.json");
    let tolerance = &fixture["tolerance"];
    let [degrees, metres, heading] = ["degrees", "metres", "heading"].map(|k| tolerance[k].as_f64().unwrap());

    for case in fixture["cases"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let placed = ifc::place(&placing(&case["placing"]));
        let expected = &case["place"];

        if expected.is_null() {
            assert_eq!(placed, None, "{name}");
            continue;
        }

        let placed = placed.unwrap_or_else(|| panic!("{name}: not placed"));
        let [lon, lat] = numbers(&expected["lonLat"]).unwrap();
        let by = if expected["from"] == "map" {
            PlacedBy::Map
        } else {
            PlacedBy::Site
        };

        assert_eq!(placed.by, by, "{name}");
        assert!(
            (placed.lon_lat.x - lon).abs() < degrees,
            "{name}: longitude {} for {lon}",
            placed.lon_lat.x
        );
        assert!(
            (placed.lon_lat.y - lat).abs() < degrees,
            "{name}: latitude {} for {lat}",
            placed.lon_lat.y
        );
        assert!(
            (placed.elevation - expected["elevation"].as_f64().unwrap()).abs() < metres,
            "{name}: elevation"
        );
        assert!(
            (placed.heading - expected["heading"].as_f64().unwrap()).abs() < heading,
            "{name}: heading {} for {}",
            placed.heading,
            expected["heading"]
        );
    }
}

/// A property's value as the fixture writes it
fn json(value: &PropertyValue) -> Value {
    match value {
        PropertyValue::Text(text) => Value::from(text.as_str()),
        PropertyValue::Number(number) => Value::from(*number),
        PropertyValue::Bool(b) => Value::from(*b),
        PropertyValue::Null => Value::Null,
    }
}

#[test]
fn each_file_has_the_storeys_elements_properties_and_placing_the_old_reader_read() {
    let fixture = fixture("ifc-model.json");
    let places = fixture_places();
    let mut read = 0;

    for recorded in fixture["models"].as_array().unwrap() {
        let file = recorded["file"].as_str().unwrap();
        // The examples' files, too large to keep here, read from `ISARD_IFC_FILES` when it names their folder
        let folder =
            std::env::var("ISARD_IFC_FILES").unwrap_or_else(|_| format!("{}/data/ifc", env!("CARGO_MANIFEST_DIR")));
        let path = format!("{folder}/{file}");
        let Ok(bytes) = std::fs::read(path) else {
            continue;
        };
        let document = Document::read(&bytes).unwrap();
        let model = document.model().unwrap();

        read += 1;
        for (storey, expected) in model.storeys.iter().zip(recorded["storeys"].as_array().unwrap()) {
            assert_eq!(storey.name, expected["name"].as_str().unwrap(), "{file}");
            assert!(
                (storey.elevation - expected["elevation"].as_f64().unwrap()).abs() < 1e-6,
                "{file}"
            );
            assert_eq!(
                storey.elements,
                expected["elements"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter_map(Value::as_u64)
                    .map(|e| e as u32)
                    .collect::<Vec<_>>(),
                "{file}: {}",
                storey.name
            );
        }
        assert_eq!(
            model.storeys.len(),
            recorded["storeys"].as_array().unwrap().len(),
            "{file}"
        );

        let elements: Vec<Value> = model
            .elements
            .iter()
            .map(|e| serde_json::json!({ "id": e.id, "type": e.class, "name": e.name, "storey": e.storey }))
            .collect();

        assert_eq!(Value::from(elements), recorded["elements"], "{file}");
        for asked in recorded["properties"].as_array().unwrap() {
            let element = asked["element"].as_u64().unwrap() as usize;
            let properties: serde_json::Map<String, Value> = document
                .properties(model.elements[element].id)
                .iter()
                .map(|(set, values)| {
                    let values = values.iter().map(|(name, value)| (name.clone(), json(value))).collect();

                    (set.clone(), Value::Object(values))
                })
                .collect();

            assert_eq!(
                widened(Value::Object(properties)),
                widened(asked["properties"].clone()),
                "{file}: element {element}"
            );
        }

        let expected = placing(&places[file]);

        assert_eq!(model.placing.unit, expected.unit, "{file}");
        assert_eq!(model.placing.crs, expected.crs, "{file}");
        assert_eq!(model.placing.site, expected.site, "{file}");
        assert_eq!(model.placing.north, expected.north, "{file}");
        for (got, want) in model
            .placing
            .map
            .unwrap_or_default()
            .iter()
            .zip(expected.map.unwrap_or_default())
        {
            assert!((got - want).abs() < 1e-9, "{file}: map conversion {got} for {want}");
        }
    }
    assert!(read >= 3, "the files of data/ifc read");
}

/// Every number as a float: the fixture writes 250 where the reader reads 250.0
fn widened(value: Value) -> Value {
    match value {
        Value::Number(n) => Value::from(n.as_f64().unwrap()),
        Value::Object(map) => Value::Object(map.into_iter().map(|(k, v)| (k, widened(v))).collect()),
        other => other,
    }
}

/// The placings recorded for the files, by file
fn fixture_places() -> serde_json::Map<String, Value> {
    fixture("ifc-place.json")["cases"]
        .as_array()
        .unwrap()
        .iter()
        .map(|case| (case["name"].as_str().unwrap().to_owned(), case["placing"].clone()))
        .collect()
}

#[test]
fn parts_are_grouped_by_color_as_the_old_storey_meshes() {
    let fixture = fixture("ifc-model.json");
    let floats = |v: &Value| {
        v.as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_f64().unwrap())
            .collect::<Vec<_>>()
    };
    let parts: Vec<Part> = fixture["storey"]["parts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| Part {
            feature: p["feature"].as_u64().unwrap() as u32,
            color: numbers(&p["color"]).unwrap().map(|c| c as f32),
            positions: floats(&p["positions"]).iter().map(|&x| x as f32).collect(),
            indices: floats(&p["indices"]).iter().map(|&x| x as u32).collect(),
        })
        .collect();
    let groups = group_by_color(&parts);
    let expected = fixture["storey"]["primitives"].as_array().unwrap();

    assert_eq!(groups.len(), expected.len());
    for (group, primitive) in groups.iter().zip(expected) {
        let widen = |values: &[f32]| values.iter().map(|&v| f64::from(v)).collect::<Vec<_>>();

        assert_eq!(widen(&group.positions), floats(&primitive["positions"]));
        assert_eq!(widen(&group.features), floats(&primitive["features"]));
        assert_eq!(
            group.indices.iter().map(|&i| f64::from(i)).collect::<Vec<_>>(),
            floats(&primitive["indices"])
        );
    }
}
