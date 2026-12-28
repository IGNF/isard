//! What a file of tiles is added to a map as (`map.addPmtiles`, `map.addMbtiles`): images or vector tiles as its
//! header or metadata says, the levels of its tiles, its credits and the names of its vector layers

use super::Description;
use serde_json::Value;

/// The deepest level a raster file is drawn at, at least: past the file's deepest, its tiles are stretched
const RASTER_MAX_ZOOM: u8 = 19;

/// A file of tiles as a layer of the map
#[derive(Debug, PartialEq, Eq)]
pub struct ArchiveLayer {
    /// Vector tiles (`mvt`), else images
    pub vector: bool,
    /// The shallowest and deepest levels of its tiles; images at least to `RASTER_MAX_ZOOM`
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
        let (min, max) = self.zooms;

        ArchiveLayer {
            vector,
            zooms: (min, if vector { max } else { max.max(RASTER_MAX_ZOOM) }),
            attribution,
            layers,
        }
    }
}

/// HTML of a file reduced to its text, escaped: credits from a file's metadata cannot run in the page. Its tags are
/// dropped, its entities `&amp;`, `&lt;`, `&gt;`, `&quot;`, `&copy;` and `&#<n>;` kept, any other `&`, `<` or `>` escaped
#[must_use]
pub fn plain_text(html: &str) -> String {
    let mut text = String::with_capacity(html.len());
    let mut rest = html;

    // The tags dropped: from a `<` to the next `>`; a `<` without one is text
    while let Some(start) = rest.find('<') {
        let Some(end) = rest[start..].find('>') else { break };

        text.push_str(&rest[..start]);
        rest = &rest[start + end + 1..];
    }
    text.push_str(rest);

    let mut out = String::with_capacity(text.len());

    for (i, c) in text.char_indices() {
        match c {
            '&' if is_entity(&text[i..]) => out.push('&'),
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            c => out.push(c),
        }
    }

    out
}

/// Whether `text` starts with one of the entities `plain_text` keeps
fn is_entity(text: &str) -> bool {
    let named = ["&amp;", "&lt;", "&gt;", "&quot;", "&copy;"];
    let numeric = text.strip_prefix("&#").is_some_and(|rest| {
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();

        digits > 0 && rest[digits..].starts_with(';')
    });

    numeric || named.iter().any(|entity| text.starts_with(entity))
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
    fn credits_lose_their_tags_and_keep_their_entities() {
        assert_eq!(
            plain_text("<a href=\"x\">© OSM</a> &copy; A&B <script>x</script> 1 < 2"),
            "© OSM &copy; A&amp;B x 1 &lt; 2"
        );
        assert_eq!(
            plain_text("&#169; &quot;IGN&quot; a > b"),
            "&#169; &quot;IGN&quot; a &gt; b"
        );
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
    fn an_mbtiles_file_lists_its_layers_from_its_json_and_images_reach_level_19() {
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
            (false, (0, 19), None)
        );
    }
}
