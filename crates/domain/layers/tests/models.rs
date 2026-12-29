//! A model layer's instances against `tests/fixtures/model-instances.json`: the numbers the page hands over (recorded by
//! the TypeScript test) made the floats the vertex shader reads, the origin and the places along the paths
//! at the map's times and the instances a camera draws (those of the blocks it shows). `ISARD_RECORD_MODELS=1` writes what this code gives.

use isard_layers::city::models::blocks::InstanceBlocks;
use isard_layers::city::models::paths::Path;
use isard_layers::city::models::{Instance, ModelLayer, instance_data};
use serde_json::{Value as Json, json};

/// The Earth's circumference at the equator (metres, 2π × 6 378 137)
const CIRCUMFERENCE: f64 = 40_075_016.685_578_5;
/// The relief under every instance (metres)
const GROUND: f64 = 100.0;

fn numbers(value: &Json) -> Vec<f64> {
    value
        .as_array()
        .expect("numbers")
        .iter()
        .map(|v| v.as_f64().unwrap_or(f64::NAN))
        .collect()
}

fn plain(numbers: impl IntoIterator<Item = f64>) -> Json {
    numbers
        .into_iter()
        .map(|n| if n.is_finite() { json!(n) } else { Json::Null })
        .collect()
}

/// What the layer makes of a case's instances
fn made(case: &Json) -> Json {
    let engine = &case["engine"];
    let standing = Instance::parse(&numbers(&engine["instances"]));
    let lengths: Vec<u32> = numbers(&engine["lengths"]).iter().map(|&n| n as u32).collect();
    let indices: Vec<u32> = numbers(&engine["indices"]).iter().map(|&n| n as u32).collect();
    let mut layer = ModelLayer::new(standing.clone(), isard_map::ground::AltitudeReference::Ground);

    layer.set_paths(
        &indices,
        Path::parse(&numbers(&engine["times"]), &numbers(&engine["points"]), &lengths),
    );

    let origin = InstanceBlocks::new(&standing, &|_| 0.0, 0.0, 1.0).origin();
    let order = InstanceBlocks::new(&standing, &|_| 0.0, 0.0, CIRCUMFERENCE)
        .order()
        .to_vec();
    let floats = instance_data(&standing, &order, glam::DVec3::new(1.0, -2.0, 3.0), origin, |_| {
        Some(GROUND)
    });
    let (min, max) = InstanceBlocks::new(&standing, &|_| 0.0, 10.0, CIRCUMFERENCE).footprint();
    let places: Vec<Json> = numbers(&case["times"])
        .iter()
        .map(|&time| {
            layer.place_at(time);

            plain(
                layer
                    .instances()
                    .iter()
                    .flat_map(|i| [i.lon, i.lat, i.altitude, i.heading]),
            )
        })
        .collect();
    let shown: Vec<Json> = case["views"]
        .as_array()
        .expect("views")
        .iter()
        .map(|v| {
            let mut camera = isard_map::camera::Camera::new(
                v["lon"].as_f64().expect("lon"),
                v["lat"].as_f64().expect("lat"),
                v["zoom"].as_f64().expect("zoom"),
            );

            camera.width = 800.0;
            camera.height = 600.0;
            camera.pitch = v["pitch"].as_f64().expect("pitch");

            let altitude = |i: usize| standing[i].altitude;
            let blocks = InstanceBlocks::new(&standing, &altitude, v["reach"].as_f64().expect("reach"), CIRCUMFERENCE);
            let mut drawn: Vec<u32> = blocks
                .visible(&[(&camera.view(), 300.0)])
                .iter()
                .flat_map(|&(first, end)| blocks.order()[first as usize..end as usize].iter().copied())
                .collect();

            drawn.sort_unstable();
            json!(drawn)
        })
        .collect();

    json!({
        "floats": plain(floats.iter().map(|&f| f64::from(f))),
        "origin": [origin.x, origin.y],
        "footprint": [min.x, min.y, max.x, max.y],
        "places": places,
        "visible": shown,
    })
}

fn close(expected: &Json, got: &Json, tolerance: f64, at: &str) {
    match (expected, got) {
        (Json::Array(a), Json::Array(b)) => {
            assert_eq!(a.len(), b.len(), "{at}: length");
            for (k, (a, b)) in a.iter().zip(b).enumerate() {
                close(a, b, tolerance, &format!("{at}[{k}]"));
            }
        }
        (Json::Number(a), Json::Number(b)) => {
            let (a, b) = (a.as_f64().expect("number"), b.as_f64().expect("number"));

            assert!(
                (a - b).abs() <= tolerance * a.abs().max(1.0),
                "{at}: expected {a}, got {b}"
            );
        }
        _ => assert_eq!(expected, got, "{at}"),
    }
}

#[test]
fn the_instances_are_made_as_the_shared_fixture_says() {
    let path = format!(
        "{}/../../../tests/fixtures/model-instances.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let mut fixture: Json = serde_json::from_str(&std::fs::read_to_string(&path).expect("fixture")).expect("JSON");
    let tolerance = fixture["tolerance"].as_f64().expect("tolerance");

    if std::env::var_os("ISARD_RECORD_MODELS").is_some() {
        for case in fixture["cases"].as_array_mut().expect("cases") {
            let Json::Object(made) = made(case) else { unreachable!() };

            case.as_object_mut().expect("case").extend(made);
        }
        std::fs::write(&path, serde_json::to_string_pretty(&fixture).expect("JSON") + "\n").expect("written");
    }

    for case in fixture["cases"].as_array().expect("cases") {
        let name = case["name"].as_str().expect("name");
        let got = made(case);

        for key in ["floats", "origin", "footprint", "places", "visible"] {
            close(&case[key], &got[key], tolerance, &format!("{name}: {key}"));
        }
    }
}
