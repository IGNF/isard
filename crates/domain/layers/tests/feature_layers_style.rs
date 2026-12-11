//! The feature layers' style evaluated in Rust against what the former TypeScript gave the engine
//! (`tests/fixtures/feature-styles.json`, recorded by `packages/typescript/test/data/feature-styles.test.ts`): each
//! case's style and properties, as the page sends them now (`sent`), must give the same floats per feature, mask, ramp
//! and layer-wide style as the former `applyStyle` and `mask` (`expected`), but for the differences its `stated` says.

use isard_layers::feature_layers::style::{FeatureStyle, StyledFeatures};
use serde_json::Value as Json;

fn fixture() -> Json {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../tests/fixtures/feature-styles.json"
    );

    serde_json::from_str(&std::fs::read_to_string(path).expect("the fixture")).expect("JSON")
}

fn numbers(value: &Json) -> Vec<f64> {
    value
        .as_array()
        .expect("a list")
        .iter()
        .map(|v| v.as_f64().expect("a number"))
        .collect()
}

fn close(name: &str, what: &str, got: &[f64], expected: &[f64], tolerance: f64) {
    assert_eq!(got.len(), expected.len(), "{name}: {what}'s length");
    for (k, (g, e)) in got.iter().zip(expected).enumerate() {
        assert!((g - e).abs() <= tolerance, "{name}: {what}[{k}] is {g}, was {e}");
    }
}

#[test]
fn each_case_gives_the_former_floats_mask_ramp_and_layer_style() {
    let fixture = fixture();
    let tolerance = fixture["tolerance"]["style"].as_f64().expect("a tolerance");

    for case in fixture["cases"].as_array().expect("cases") {
        let name = case["name"].as_str().expect("a name");
        // A difference written in the fixture's `stated`
        let tolerance = case["tolerance"].as_f64().unwrap_or(tolerance);
        let sent = &case["sent"];
        let expected = &case["expected"];
        let count = case["properties"].as_array().expect("properties").len();
        let mut features = StyledFeatures::new(count);
        let style = FeatureStyle::parse(
            case["layer"].as_str().expect("a kind"),
            sent["style"].as_str().expect("a style"),
        )
        .expect("a style");

        assert_eq!(
            style.reads_properties(),
            sent["properties"].is_string(),
            "{name}: properties sent when read"
        );
        if let Some(properties) = sent["properties"].as_str() {
            features.set_properties(properties).expect("properties");
        }

        let ramp = style.ramp.clone();
        let layer = style.layer;
        let (floats, mask) = features.set_style(style, sent["now"].as_f64().expect("the map's time"));
        let floats: Vec<f64> = floats.iter().map(|&f| f64::from(f)).collect();

        close(name, "style", &floats, &numbers(&expected["style"]), tolerance);
        assert_eq!(
            mask.iter().map(|&m| f64::from(m)).collect::<Vec<_>>(),
            numbers(&expected["mask"]),
            "{name}: mask"
        );
        match (&ramp, &expected["ramp"]) {
            (None, Json::Null) => {}
            (Some(ramp), json) => {
                let rgba: Vec<f64> = ramp.rgba.iter().map(|&b| f64::from(b)).collect();

                assert_eq!(rgba, numbers(&json["rgba"]), "{name}: ramp");
                close(
                    name,
                    "ramp's range",
                    &[f64::from(ramp.min), f64::from(ramp.max)],
                    &[json["min"].as_f64().expect("min"), json["max"].as_f64().expect("max")],
                    tolerance,
                );
            }
            (None, _) => panic!("{name}: no ramp"),
        }

        let opacity: Vec<f64> = layer.opacity.iter().flatten().map(|&f| f64::from(f)).collect();

        close(
            name,
            "opacity",
            &opacity,
            &numbers(&expected["layer"]["opacity"]),
            tolerance,
        );
        assert_eq!(
            layer.min_zoom,
            expected["layer"]["minZoom"].as_f64().expect("minZoom"),
            "{name}"
        );
        assert_eq!(
            layer.max_zoom,
            expected["layer"]["maxZoom"].as_f64().expect("maxZoom"),
            "{name}"
        );
        assert_eq!(
            layer.visible,
            expected["layer"]["visible"].as_bool().expect("visible"),
            "{name}"
        );
    }
}

#[test]
fn a_time_that_changes_which_features_stand_gives_a_new_mask() {
    let mut features = StyledFeatures::new(2);
    let style = FeatureStyle::parse("fills", r#"{"time": {"start": "from"}}"#).expect("a style");

    features
        .set_properties(r#"[{"from": 2000}, {"from": 2010}]"#)
        .expect("properties");
    assert_eq!(features.set_style(style, 0.0).1, [0, 0]);
    assert_eq!(features.set_time(1.0), None, "the same features stand");
    assert_eq!(features.set_time(1.0e12), Some([255, 0].as_slice()));
}
