//! The feature layers' style evaluated in Rust against what the former TypeScript gave the engine
//! (`tests/fixtures/feature-styles.json`, recorded by `packages/typescript/test/data/feature-styles.test.ts`): each
//! case's style and properties, as the page sends them now (`sent`), must give the same floats per feature, mask, ramp
//! and layer-wide style as the former `applyStyle` and `mask` (`expected`), but for the differences its `stated` says.

use isard_graphic_engine::renderer::feature_tables::{FLOATS, SECOND_COLOR, SIZE, SIZE2};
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

#[test]
fn arithmetic_on_a_property_a_feature_does_not_have_gives_the_style_s_default() {
    let mut features = StyledFeatures::new(2);
    let style = FeatureStyle::parse(
        "circles",
        r#"{"radius": ["*", ["get", "lanes"], 2], "strokeWidth": ["+", ["coalesce", ["get", "lanes"], 1], 1],
             "strokeColor": ["rgb", ["*", ["get", "lanes"], 85], 0, 0], "filter": ["!=", ["-", ["get", "lanes"]], 0]}"#,
    )
    .expect("a style");

    features.set_properties(r#"[{"lanes": 3}, {}]"#).expect("properties");

    let (floats, mask) = features.set_style(style, 0.0);
    let feature = |index: usize| &floats[index * FLOATS..(index + 1) * FLOATS];
    let red = [1.0, 0.0, 0.0, 1.0];
    let white = [1.0; 4];

    assert_eq!(feature(0)[SECOND_COLOR..SECOND_COLOR + 4], red);
    assert_eq!(feature(1)[SECOND_COLOR..SECOND_COLOR + 4], white);
    // The four values of each size, after its four zooms
    assert_eq!(feature(0)[SIZE + 4..SIZE + 8], [6.0; 4]);
    assert_eq!(feature(1)[SIZE + 4..SIZE + 8], [5.0; 4], "a circle's default radius");
    assert_eq!(feature(1)[SIZE2 + 4..SIZE2 + 8], [2.0; 4], "the style's own fallback");
    assert_eq!(mask, [255, 0], "a filter in error drops the feature");
}

#[test]
fn a_property_a_feature_does_not_have_gives_the_style_s_default() {
    let first = |kind: &str, style: &str| {
        let mut features = StyledFeatures::new(1);

        features.set_properties("[{}]").expect("properties");
        features
            .set_style(FeatureStyle::parse(kind, style).expect("a style"), 0.0)
            .0
    };
    let circle = first(
        "circles",
        r#"{"radius": ["get", "size"], "strokeColor": ["get", "stroke"]}"#,
    );
    let line = first(
        "lines",
        r#"{"width": ["interpolate", ["linear"], ["get", "lanes"], 0, 3, 4, 9]}"#,
    );

    assert_eq!(circle[SIZE + 4..SIZE + 8], [5.0; 4]);
    assert_eq!(circle[SECOND_COLOR..SECOND_COLOR + 4], [1.0; 4]);
    assert_eq!(line[SIZE + 4..SIZE + 8], [1.0; 4]);

    // An outline without a color of its own: its volume's
    for outline in [r#"["get", "edge"]"#, r#"["rgb", ["get", "edge"], 0, 0]"#, "null"] {
        let volume = first(
            "volumes",
            &format!(r##"{{"color": "#0f0", "outlineColor": {outline}}}"##),
        );

        assert_eq!(
            volume[SECOND_COLOR..SECOND_COLOR + 4],
            [0.0, 1.0, 0.0, 1.0],
            "{outline}"
        );
    }
}

/// The defaults of a style of the public API (`#[api(default = "…")]`) for the fields given, read in its declaration:
/// each field's name in the style's JSON and its value, None for `undefined`
fn declared(source: &str, style: &str, fields: &[&str]) -> serde_json::Map<String, Json> {
    let (_, style) = source.split_once(&format!("pub struct {style} {{")).expect("its style");
    let (style, _) = style.split_once("\n}").expect("the style's end");

    fields
        .iter()
        .map(|field| {
            let (before, _) = style.split_once(&format!("pub {field}:")).expect("its field");
            let (_, default) = before.rsplit_once("default = \"").expect("its default");
            let (default, _) = default.split_once("\")]").expect("the default's end");
            let value = match default {
                "undefined" => Json::Null,
                text => serde_json::from_str(&text.replace('\'', "\"")).expect("a value"),
            };
            let name = match *field {
                "stroke_color" => "strokeColor",
                "stroke_width" => "strokeWidth",
                "outline_color" => "outlineColor",
                "outline_width" => "outlineWidth",
                name => name,
            };

            (name.to_owned(), value)
        })
        .collect()
}

#[test]
fn a_feature_without_a_value_takes_the_defaults_the_public_api_declares() {
    let features = include_str!("../src/feature_layers/api.rs");
    let extrusions = include_str!("../src/city/extrusion/api.rs");
    let volumes = include_str!("../src/city/volumes/api.rs");
    let kinds: [(&str, &str, &str, &[&str]); 5] = [
        ("lines", features, "LineStyle", &["color", "width"]),
        (
            "circles",
            features,
            "CircleStyle",
            &["color", "radius", "stroke_color", "stroke_width"],
        ),
        ("fills", features, "FillStyle", &["color"]),
        ("extrusions", extrusions, "ExtrusionStyle", &["color", "base"]),
        (
            "volumes",
            volumes,
            "VolumeStyle",
            &["color", "outline_color", "outline_width"],
        ),
    ];
    let floats = |kind: &str, style: &Json| {
        let mut features = StyledFeatures::new(1);

        features.set_properties("[{}]").expect("properties");
        features
            .set_style(FeatureStyle::parse(kind, &style.to_string()).expect("a style"), 0.0)
            .0
    };

    for (kind, source, style, fields) in kinds {
        let defaults = declared(source, style, fields);
        let each = |value: Json| Json::Object(defaults.keys().map(|name| (name.clone(), value.clone())).collect());
        let expected = floats(kind, &Json::Object(defaults.clone()));

        assert_eq!(
            floats(kind, &each(serde_json::json!(["get", "nope"]))),
            expected,
            "{kind}: an expression"
        );
        assert_eq!(
            floats(kind, &each(serde_json::json!({ "values": [null] }))),
            expected,
            "{kind}: a function"
        );
        assert_eq!(floats(kind, &serde_json::json!({})), expected, "{kind}: nothing given");
    }
}

#[test]
fn a_building_without_a_height_is_left_flat_rather_than_given_the_default_one() {
    let floats = |height: Json| {
        let mut features = StyledFeatures::new(1);
        let style = serde_json::json!({ "height": height }).to_string();

        features.set_properties("[{}]").expect("properties");
        features
            .set_style(FeatureStyle::parse("extrusions", &style).expect("a style"), 0.0)
            .0
    };
    let flat = floats(serde_json::json!(0));

    assert_eq!(floats(serde_json::json!(["get", "height"])), flat);
    assert_eq!(floats(serde_json::json!({ "values": [null] })), flat);
    assert_ne!(floats(serde_json::json!(6)), flat);
}
