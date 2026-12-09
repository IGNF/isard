//! A picked feature of a vector tile read from a tile the visual tests recorded (`tests/fixtures/mvt.json`), against
//! the MVT reader's whole read of the same tile

use isard_data::features::PropertyValue;
use isard_layers::vector_tiles::mvt::decode;
use isard_layers::vector_tiles::pick::TileFeatures;

/// A tile recorded by the visual tests, as `tests/fixtures/mvt.json` lists them
fn recorded_tile() -> Vec<u8> {
    let fixture: serde_json::Value =
        serde_json::from_str(include_str!("../../../../tests/fixtures/mvt.json")).expect("the MVT fixture");
    let path = fixture["tiles"][0]["file"].as_str().expect("a tile's path");
    let bytes = std::fs::read(format!("{}/../../../{path}", env!("CARGO_MANIFEST_DIR"))).expect("the tile");

    if bytes.starts_with(&[0x1f, 0x8b]) {
        let mut out = Vec::new();

        std::io::Read::read_to_end(&mut flate2::read::GzDecoder::new(&bytes[..]), &mut out).expect("ungzipped");

        out
    } else {
        bytes
    }
}

#[test]
fn a_picked_feature_has_the_properties_the_reader_gives_it() {
    let bytes = recorded_tile();
    let layers = decode(&bytes, |_| true).expect("a tile");
    let (l, layer) = layers
        .iter()
        .enumerate()
        .find(|(_, l)| l.len() > 1)
        .expect("a layer of features");
    let tile = TileFeatures {
        source_tile: [0; 3],
        source: bytes.as_slice().into(),
        layer_names: layers.iter().map(|l| l.name.clone()).collect(),
        features: vec![l as u32, 1],
    };
    let picked = tile.feature(0).expect("read").expect("a feature");
    let expected: Vec<(String, PropertyValue)> = layer
        .feature(1)
        .expect("its second feature")
        .properties()
        .map(|(k, v)| (k.to_owned(), v.into()))
        .collect();

    assert_eq!(picked.source_layer, layer.name);
    assert_eq!(picked.properties, expected);
}

#[test]
fn a_background_or_a_number_past_the_features_is_no_feature() {
    let tile = TileFeatures {
        source_tile: [0; 3],
        source: recorded_tile().into(),
        layer_names: vec!["water".to_owned()],
        features: vec![u32::MAX, 0],
    };

    assert_eq!(tile.feature(0).expect("read"), None);
    assert_eq!(tile.feature(1).expect("read"), None);
}
