//! What a file of tiles is added to a map as (`map.addPmtiles`, `map.addMbtiles`): images or vector tiles as its
//! header or metadata says, the levels of its tiles, its credits and the names of its vector layers

use super::Description;
use isard_graphic_engine::formats::html::plain_text;
use serde_json::Value;

/// A file of tiles as a layer of the map
#[derive(Debug, PartialEq, Eq)]
pub struct ArchiveLayer {
    /// Vector tiles (`mvt`), else images
    pub vector: bool,
    /// The shallowest and deepest levels of its tiles: past the deepest, its tiles are stretched
    pub zooms: (u8, u8),
    /// Its `attribution` metadata reduced to text (`plain_text`), if any
    pub attribution: Option<String>,
    /// The names of its vector layers (`vector_layers` of its metadata, or of an `MBTiles` file's `json`)
    pub layers: Vec<String>,
}

impl Description {
    /// What the file is added to a map as
    #[must_use]
    pub fn layer(&self) -> ArchiveLayer {
        let metadata: Value = serde_json::from_str(&self.metadata).unwrap_or(Value::Null);
        let vector = self.tile_type == "mvt";
        let attribution = metadata["attribution"]
            .as_str()
            .filter(|credit| !credit.is_empty())
            .map(plain_text);
        // A PMTiles archive's metadata holds its vector layers; an MBTiles file's, in its `json` text
        let inner: Value = metadata["json"]
            .as_str()
            .and_then(|json| serde_json::from_str(json).ok())
            .unwrap_or(Value::Null);
        let listed = metadata["vector_layers"]
            .as_array()
            .or_else(|| inner["vector_layers"].as_array());
        let layers = listed
            .into_iter()
            .flatten()
            .filter_map(|layer| layer["id"].as_str().map(str::to_owned))
            .collect();
        ArchiveLayer {
            vector,
            zooms: self.zooms,
            attribution,
            layers,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn description(tile_type: &str, zooms: (u8, u8), metadata: &str) -> Description {
        Description {
            tile_type: tile_type.to_owned(),
            zooms,
            bounds: None,
            metadata: metadata.to_owned(),
        }
    }

    #[test]
    fn a_pmtiles_archive_of_vector_tiles_lists_its_layers() {
        let layer = description(
            "mvt",
            (0, 14),
            r#"{"attribution":"<b>OSM</b>","vector_layers":[{"id":"roads"},{"id":"water"},{}]}"#,
        )
        .layer();

        assert_eq!(
            layer,
            ArchiveLayer {
                vector: true,
                zooms: (0, 14),
                attribution: Some("OSM".to_owned()),
                layers: vec!["roads".to_owned(), "water".to_owned()],
            }
        );
    }

    #[test]
    fn an_mbtiles_file_lists_its_layers_from_its_json_and_images_keep_its_zooms() {
        let vector = description(
            "mvt",
            (2, 10),
            r#"{"json":"{\"vector_layers\":[{\"id\":\"places\"}]}"}"#,
        )
        .layer();
        let images = description("png", (0, 12), r#"{"attribution":""}"#).layer();

        assert_eq!(vector.layers, vec!["places".to_owned()]);
        assert_eq!(
            (images.vector, images.zooms, images.attribution),
            (false, (0, 12), None)
        );
    }
}
