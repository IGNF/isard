//! The map's body and atmosphere, and the metres between two points of its ground, as the former TypeScript read them
//! (`tests/fixtures/map-settings.json`).

use glam::DVec2;
use isard_layers::backdrop::Atmosphere;
use isard_layers::backdrop::settings::CelestialBody;
use isard_map::camera::scale::ground_distance;
use serde_json::Value;

fn fixture() -> Value {
    serde_json::from_str(include_str!("../../../../tests/fixtures/map-settings.json")).expect("the fixture")
}

fn cases<'a>(fixture: &'a Value, name: &str) -> &'a Vec<Value> {
    fixture[name].as_array().expect("cases")
}

/// `found`, of 32-bit floats, is `expected`
fn same(found: &[f32], expected: &Value) -> bool {
    let expected: Vec<f64> = serde_json::from_value(expected.clone()).expect("numbers");

    found.len() == expected.len()
        && found
            .iter()
            .zip(&expected)
            .all(|(a, b)| (f64::from(*a) - b).abs() < 1e-7)
}

#[test]
fn a_body_named_or_described_has_its_size_its_halo_and_its_color() {
    for case in cases(&fixture(), "bodies") {
        let given = &case["given"];
        let CelestialBody { body, halo, color } = CelestialBody::from_json(&given.to_string()).expect("a body");
        let number = |value: &Value| value.as_f64().expect("a number");

        assert_eq!(
            (body.radius, body.flattening, body.relief),
            (
                number(&case["radius"]),
                number(&case["flattening"]),
                (number(&case["relief"][0]), number(&case["relief"][1]))
            ),
            "{given}"
        );
        assert!(same(&halo, &case["halo"]), "{given}: {halo:?}");
        assert!(same(&color, &case["color"]), "{given}: {color:?}");
    }
    assert!(CelestialBody::from_json("\"venus\"").is_err());
}

#[test]
fn an_atmosphere_has_maplibre_s_defaults_for_what_it_leaves_out() {
    for case in cases(&fixture(), "atmospheres") {
        let given = &case["given"];
        let found = Atmosphere::from_json(&given.to_string()).expect("an atmosphere");
        let blends = [found.sky_horizon_blend, found.horizon_fog_blend, found.fog_ground_blend];
        let numbers = [found.sky, found.horizon, found.fog, blends].concat();

        assert!(same(&numbers, &case["numbers"]), "{given}: {numbers:?}");
    }
}

#[test]
fn metres_between_two_points_of_the_ground() {
    for case in cases(&fixture(), "distances") {
        let point = |name: &str| -> DVec2 {
            serde_json::from_value::<[f64; 2]>(case[name].clone())
                .expect("a point")
                .into()
        };
        let radius = case["radius"].as_f64().expect("a radius");
        let found = ground_distance(point("from"), point("to"), radius);

        assert!(
            (found - case["metres"].as_f64().expect("metres")).abs() < 1e-6,
            "{case}: {found}"
        );
    }
}
