//! The map's body and atmosphere read from their options (`tests/fixtures/map-settings.json`).

use isard_layers::backdrop::Atmosphere;
use isard_layers::backdrop::settings::CelestialBody;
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
}

#[test]
fn a_wrong_body_is_told_what_a_body_is() {
    for given in ["\"venus\"", "{\"color\":\"#fff\"}", "3"] {
        let message = CelestialBody::from_json(given).expect_err("not a body");

        for said in [given, "earth", "moon", "mars", "radius"] {
            assert!(message.contains(said), "{message}");
        }
    }
}

#[test]
fn what_is_not_a_color_or_a_relief_is_refused_naming_the_option() {
    for (given, said) in [
        (r#"{"radius":1000,"color":"nocolor"}"#, "body: color: \"nocolor\""),
        (
            r#"{"radius":1000,"atmosphere":"nocolor"}"#,
            "body: atmosphere: \"nocolor\"",
        ),
        // Its lowest height above its datum, and the two the other way round
        (r#"{"radius":1000,"relief":[5,10]}"#, "body: relief: [5, 10]"),
        (r#"{"radius":1000,"relief":[10,-10]}"#, "body: relief: [10, -10]"),
    ] {
        let message = CelestialBody::from_json(given).expect_err("not a body");

        assert!(message.starts_with(said), "{message}");
    }
    assert_eq!(
        Atmosphere::from_json(r#"{"fogColor":"nocolor"}"#).expect_err("not an atmosphere"),
        "atmosphere: fogColor: \"nocolor\" is not a CSS color"
    );
}

#[test]
fn a_wrong_atmosphere_is_refused_naming_the_option() {
    for given in ["{\"skyColor\":5}", "{\"fogGroundBlend\":\"low\"}", "false"] {
        let message = Atmosphere::from_json(given).expect_err("not an atmosphere");

        assert!(message.starts_with("atmosphere: "), "{message}");
    }
}

#[test]
fn an_atmosphere_has_isard_s_defaults_for_what_it_leaves_out() {
    for case in cases(&fixture(), "atmospheres") {
        let given = &case["given"];
        let found = Atmosphere::from_json(&given.to_string()).expect("an atmosphere");
        let blends = [found.sky_horizon_blend, found.horizon_fog_blend, found.fog_ground_blend];
        let numbers = [found.sky, found.horizon, found.fog, blends].concat();

        assert!(same(&numbers, &case["numbers"]), "{given}: {numbers:?}");
    }
}
