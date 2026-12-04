//! A picked feature of a vector tile, read from its source tile's own bytes, as MapLibre and maplibre-native read it:
//! the task hands the source tile's MVT bytes over once with the tile, the engine keeps them with the tile (shared by
//! the tiles cut from it past the source's deepest level), and the feature touched is read on demand by `mvt`. No copy
//! of the properties is kept per tile (`docs/contribute/target.md`, "Picking").

use super::mvt::{self, Value};
use std::sync::Arc;

/// What a tile kept engine-side needs to tell its features apart: its source tile's level, column, row and bytes, the names of the source's
/// layers its style read (`PreparedTile::layer_names`), and each styled feature's layer and feature in them (the column
/// `features` of `prepare`, two numbers a feature; a background's past the layers)
#[derive(Clone, Debug, Default)]
pub struct TileFeatures {
    /// The source tile's level, column and row, which tell the tiles cut from the same source tile
    pub source_tile: [u32; 3],
    /// The source tile's MVT bytes, shared by the tiles cut from it
    pub source: Arc<[u8]>,
    /// The source's layers read, by their index in `features`
    pub layer_names: Vec<String>,
    /// Per styled feature: its layer's index in `layer_names`, its index in that layer
    pub features: Vec<u32>,
}

/// A feature picked: its source layer and its properties, in the tile's order
#[derive(Clone, Debug, PartialEq)]
pub struct PickedFeature {
    /// The source layer it was read from
    pub source_layer: String,
    /// Its properties, keys and values
    pub properties: Vec<(String, Property)>,
}

/// A property's value, owned (`mvt::Value` borrows the tile)
#[derive(Clone, Debug, PartialEq)]
pub enum Property {
    /// A string
    String(String),
    /// A number
    Number(f64),
    /// A boolean
    Bool(bool),
}

impl From<Value<'_>> for Property {
    fn from(value: Value<'_>) -> Self {
        match value {
            Value::String(text) => Self::String(text.to_owned()),
            Value::Number(number) => Self::Number(number),
            Value::Bool(flag) => Self::Bool(flag),
        }
    }
}

impl TileFeatures {
    /// The styled feature `styled` read from the source tile: None for a background or a number past the features
    ///
    /// # Errors
    ///
    /// The source tile is malformed (`mvt::Error`)
    pub fn feature(&self, styled: usize) -> Result<Option<PickedFeature>, mvt::Error> {
        let (Some(&layer), Some(&feature)) = (self.features.get(styled * 2), self.features.get(styled * 2 + 1)) else {
            return Ok(None);
        };
        let Some(name) = self.layer_names.get(layer as usize) else {
            return Ok(None);
        };
        let Some(layer) = mvt::decode_one_feature(&self.source, name, feature as usize)? else {
            return Ok(None);
        };
        let Some(read) = layer.feature(0) else {
            return Ok(None);
        };

        Ok(Some(PickedFeature {
            source_layer: name.clone(),
            properties: read
                .properties()
                .map(|(key, value)| (key.to_owned(), value.into()))
                .collect(),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vector_tiles::mvt::decode;

    /// A tile recorded by the visual tests, as `tests/fixtures/mvt.json` lists them
    fn recorded_tile() -> Vec<u8> {
        let fixture: serde_json::Value =
            serde_json::from_str(include_str!("../../../../../tests/fixtures/mvt.json")).expect("the MVT fixture");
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
        let expected: Vec<(String, Property)> = layer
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

    #[test]
    fn a_malformed_source_is_an_error() {
        let tile = TileFeatures {
            source_tile: [0; 3],
            source: Arc::from(&[0x1a, 0xff, 0xff, 0xff, 0xff, 0x0f][..]),
            layer_names: vec!["water".to_owned()],
            features: vec![0, 0],
        };

        assert!(tile.feature(0).is_err());
    }
}
