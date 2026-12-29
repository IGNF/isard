//! The one-tile tileset of a scene of splats placed by hand (`city::splats`), against
//! what was recorded (`tests/fixtures/splats-placement.json`): for positions on both hemispheres, headings, scales, the three up axes and a radius, the up axis
//! told to the decoder, the bounding sphere, the file as the content and the root's transform to a micrometre.

use isard_layers::city::splats::{Placement, tileset};
use serde_json::Value as Json;

fn fixture() -> Json {
    let path = format!(
        "{}/../../../tests/fixtures/splats-placement.json",
        env!("CARGO_MANIFEST_DIR")
    );

    serde_json::from_str(&std::fs::read_to_string(path).expect("fixture")).expect("JSON")
}

#[test]
fn the_tilesets_are_the_ones_recorded() {
    for case in fixture()["cases"].as_array().expect("cases") {
        let options = &case["options"];
        let url = options["url"].as_str().expect("a URL");
        let placement: Placement = serde_json::from_value(options.clone()).expect("a placement");
        let made: Json = serde_json::from_str(&tileset(url, &placement)).expect("JSON");
        let recorded = &case["tileset"];

        assert_eq!(made["asset"], recorded["asset"], "{url}: asset");
        assert_eq!(made["root"]["content"], recorded["root"]["content"], "{url}: content");
        assert_eq!(made["root"]["refine"], recorded["root"]["refine"], "{url}: refine");

        let numbers = |json: &Json| -> Vec<f64> {
            json.as_array()
                .expect("numbers")
                .iter()
                .map(|n| n.as_f64().expect("a number"))
                .collect()
        };
        let pairs = [
            (&made["root"]["transform"], &recorded["root"]["transform"]),
            (
                &made["root"]["boundingVolume"]["sphere"],
                &recorded["root"]["boundingVolume"]["sphere"],
            ),
        ];

        for (made, recorded) in pairs {
            let (made, recorded) = (numbers(made), numbers(recorded));

            assert_eq!(made.len(), recorded.len(), "{url}: its numbers");
            for (m, r) in made.iter().zip(&recorded) {
                assert!((m - r).abs() < 1e-6, "{url}: {m} against {r}");
            }
        }
    }
}
