//! The rules of a vector layer's style layers, against what the SDK's TypeScript gave for them
//! (`tests/fixtures/vector-layer-rules.json`, recorded by a script removed with it): Positron, Liberty, PLAN IGN grey
//! and the closed network's style, served from the visual tests' recordings, at six zooms. The TypeScript evaluated a
//! value of the zoom at the camera's zoom; a rule follows it as a curve through its stops and whole zooms
//! (`Expression::zoom_stops`), equal at those zooms and linear between them.

use isard_data::style::layer::{Cap, Join, Kind};
use isard_layers::maplibre_style::{json::Json, rule::rule};
use serde_json::Value;
use std::io::Read;

/// The repository's root
const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../..");

/// How far a value may be from the TypeScript's
const TOLERANCE: f64 = 1e-4;

/// A recorded response's body, by its URL
fn recorded(url: &str) -> String {
    let dir = format!("{ROOT}/tests/visual/fixtures");
    let manifest: Value =
        serde_json::from_str(&std::fs::read_to_string(format!("{dir}/manifest.json")).expect("the manifest"))
            .expect("JSON");
    let (hash, _) = manifest
        .as_object()
        .expect("an object")
        .iter()
        .find(|(_, r)| r["url"] == url && r["status"] == 200)
        .expect("recorded");
    let mut body = String::new();

    flate2::read::GzDecoder::new(std::fs::File::open(format!("{dir}/{hash}.gz")).expect("the body"))
        .read_to_string(&mut body)
        .expect("ungzipped");

    body
}

/// An opacity as the fixture writes it at `zoom`: a number, or zoom stops linear between them
fn opacity_at(opacity: &Value, zoom: f64) -> f64 {
    let Some(stops) = opacity.as_array() else {
        return opacity.as_f64().expect("a number");
    };
    let stops: Vec<(f64, f64)> = stops
        .iter()
        .map(|s| (s[0].as_f64().expect("a zoom"), s[1].as_f64().expect("a value")))
        .collect();
    let after = stops.partition_point(|(z, _)| *z <= zoom);

    match (after.checked_sub(1).map(|i| stops[i]), stops.get(after)) {
        (Some((z0, v0)), Some(&(z1, v1))) => v0 + (v1 - v0) * (zoom - z0) / (z1 - z0),
        (Some((_, v)), None) | (None, Some(&(_, v))) => v,
        (None, None) => 1.0,
    }
}

#[test]
fn a_style_layer_s_rule_is_what_the_typescript_drew_it_by() {
    let fixture: Value =
        serde_json::from_str(include_str!("../../../../tests/fixtures/vector-layer-rules.json")).expect("the fixture");
    let zooms: Vec<f64> = fixture["zooms"]
        .as_array()
        .expect("zooms")
        .iter()
        .filter_map(Value::as_f64)
        .collect();

    for case in fixture["cases"].as_array().expect("cases") {
        let style = Json::parse(&recorded(case["url"].as_str().expect("a URL"))).expect("a style");
        let expected = case["layers"].as_array().expect("layers");
        let layers = style.get("layers").and_then(Json::as_array).expect("layers");
        let drawn: Vec<_> = layers.iter().filter_map(|l| rule(l, false).map(|_| l)).collect();

        assert_eq!(drawn.len(), expected.len(), "{}: the layers drawn", case["name"]);
        for (layer, want) in drawn.into_iter().zip(expected) {
            let at = format!("{} {}", case["name"], want["id"]);
            let rule = rule(layer, want["lit"] == true).expect("drawn");
            let kind = match rule.kind {
                Kind::Fill => "fill",
                Kind::Line => "line",
                Kind::Extrusion => "extrusion",
                Kind::Circle => "circle",
            };

            assert_eq!(kind, want["kind"], "{at}: kind");
            assert_eq!(Some(rule.min_zoom), want["minZoom"].as_f64(), "{at}: minzoom");
            assert_eq!(Some(rule.max_zoom), want["maxZoom"].as_f64(), "{at}: maxzoom");
            assert_eq!(rule.visible, want["visible"] == true, "{at}: visible");
            assert_eq!(rule.patterned, want["patterned"] == true, "{at}: patterned");
            assert_eq!(
                rule.translate_viewport,
                want["translateAnchor"] == "viewport",
                "{at}: anchor"
            );
            assert_eq!(rule.lit, want["lit"] == true, "{at}: lit");

            for (zoom, row) in zooms.iter().zip(want["atZooms"].as_array().expect("rows")) {
                let values = rule.at(*zoom);
                let row = row.as_array().expect("a row");
                let cap = match values.cap {
                    Cap::Butt => "butt",
                    Cap::Round => "round",
                    Cap::Square => "square",
                };
                let join = match values.join {
                    Join::Round => "round",
                    Join::Miter => "miter",
                    Join::Bevel => "bevel",
                };
                let numbers = [values.miter_limit, values.translate[0], values.translate[1]]
                    .into_iter()
                    .chain(values.dash);
                let close =
                    |got: f32, want: &Value| (f64::from(got) - want.as_f64().expect("a number")).abs() <= TOLERANCE;

                assert_eq!(
                    (cap, join),
                    (row[0].as_str().expect("cap"), row[1].as_str().expect("join")),
                    "{at} z{zoom}"
                );
                assert!(
                    numbers.zip(&row[2..]).all(|(g, w)| close(g, w)),
                    "{at} z{zoom}: {values:?} != {row:?}"
                );
                assert!(
                    (f64::from(rule.opacity.at(*zoom)) - opacity_at(&want["opacity"], *zoom)).abs() <= TOLERANCE,
                    "{at} z{zoom}: opacity {} != {}",
                    rule.opacity.at(*zoom),
                    want["opacity"]
                );
            }
        }
    }
}
