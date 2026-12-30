//! An OGC API's collections (OGC API - Common, part 2: `/collections`): each one's id, title, extent, CRSs and where
//! its tiles are, as the service says them. Its features are read by `ogcFeatures` with its id, its tiles by `ogcTiles`
//! with its `tiles` URL: a tileset's metadata (OGC API - Tiles) read by `read_tileset`, its tile matrix set where it is
//! not Web Mercator read by `isard-layers::xyz::tile_matrix_set` (the two composed by the services module).

use crate::{ServiceError, get_json, unreadable};
use isard_graphic_engine::formats::html::plain_text;
use isard_system::{Fetch, url};
use serde::{Deserialize, Serialize};

/// A collection of an OGC API service
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(isard_api, api(record, module = "services"))]
pub struct OgcCollection {
    /// Its id in the service's paths (`collections/<id>/items`)
    pub id: String,
    /// Its title, for people (its id when it has none)
    pub title: String,
    /// What it says of itself
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// What its items are (`feature`, `record`), when it says
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item_type: Option<String>,
    /// Its extent: west, south, east, north (degrees, CRS84), when it says
    #[cfg_attr(
        isard_api,
        api(ts = "[west: number, south: number, east: number, north: number] | undefined")
    )]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bounds: Option<[f64; 4]>,
    /// The CRS its data is stored in (a URI), when it says
    #[serde(skip_serializing_if = "Option::is_none")]
    pub storage_crs: Option<String>,
    /// The CRSs its features can be asked in (URIs; the service's list where it refers to it)
    pub crs: Vec<String>,
    /// Its tilesets' URL (vector or map tiles), for `ogcTiles`, when it has some
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tiles: Option<String>,
}

/// The collections of the OGC API service whose landing page is `url`
///
/// # Errors
///
/// The request failed, nothing is there, or the answer is not a list of collections
pub async fn collections<F: Fetch<Body = Vec<u8>>>(fetch: &F, url: &str) -> Result<Vec<OgcCollection>, ServiceError> {
    let asked = collections_url(url);
    let answer: Answer = get_json(fetch, &asked)
        .await?
        .ok_or_else(|| ServiceError::Missing { url: asked.clone() })?;

    read(answer, &asked)
}

/// The URL of a service's collections, from its landing page (its query kept: a key), in JSON whatever
/// format the page was asked in (`f`)
#[must_use]
pub fn collections_url(url: &str) -> String {
    let (page, query) = url
        .split_once('?')
        .map_or((url, None), |(page, query)| (page, Some(query)));
    let page = page.trim_end_matches('/');

    match query {
        Some(query) => {
            let kept: String = query
                .split('&')
                .filter(|parameter| !parameter.is_empty() && !parameter.starts_with("f="))
                .flat_map(|parameter| [parameter, "&"])
                .collect();

            format!("{page}/collections?{kept}f=json")
        }
        None => format!("{page}/collections?f=json"),
    }
}

/// The collections of an answer of `/collections`, read from `asked`
///
/// # Errors
///
/// The answer is not JSON of a list of collections
pub fn parse(json: &[u8], asked: &str) -> Result<Vec<OgcCollection>, ServiceError> {
    let answer: Answer = serde_json::from_slice(json).map_err(|e| unreadable(asked, &e))?;

    read(answer, asked)
}

/// The collections isard can read of an answer; one that is malformed is left out, all of them an error
fn read(answer: Answer, asked: &str) -> Result<Vec<OgcCollection>, ServiceError> {
    let (collections, refused): (Vec<_>, Vec<_>) = answer
        .collections
        .into_iter()
        .map(serde_json::from_value::<Collection>)
        .partition(Result::is_ok);

    if collections.is_empty()
        && let Some(Err(why)) = refused.first()
    {
        return Err(unreadable(asked, why));
    }

    Ok(collections
        .into_iter()
        .flatten()
        .map(|c| {
            let crs = c
                .crs
                .into_iter()
                .flat_map(|crs| {
                    // `#/crs`: the service's own list
                    if crs == "#/crs" { answer.crs.clone() } else { vec![crs] }
                })
                .collect();
            let tiles = c
                .links
                .iter()
                .find(|l| l.rel.ends_with("tilesets-vector") || l.rel.ends_with("tilesets-map"))
                .map(|l| url::resolve(asked, &l.href));
            let bounds = c
                .extent
                .and_then(|e| e.spatial)
                .and_then(|s| s.bbox.into_iter().next())
                .and_then(|b| match b[..] {
                    // Without heights, or with them (minimum x, y, z, maximum x, y, z)
                    [west, south, east, north] | [west, south, _, east, north, _] => Some([west, south, east, north]),
                    _ => None,
                });

            OgcCollection {
                title: c.title.unwrap_or_else(|| c.id.clone()),
                id: c.id,
                description: c.description,
                item_type: c.item_type,
                bounds,
                storage_crs: c.storage_crs,
                crs,
                tiles,
            }
        })
        .collect())
}

/// An answer of `/collections`, what isard reads of it
#[derive(Deserialize)]
struct Answer {
    collections: Vec<serde_json::Value>,
    #[serde(default)]
    crs: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Collection {
    id: String,
    title: Option<String>,
    description: Option<String>,
    item_type: Option<String>,
    extent: Option<Extent>,
    storage_crs: Option<String>,
    #[serde(default)]
    crs: Vec<String>,
    #[serde(default)]
    links: Vec<Link>,
}

#[derive(Deserialize)]
struct Extent {
    spatial: Option<Spatial>,
}

#[derive(Deserialize)]
struct Spatial {
    #[serde(default)]
    bbox: Vec<Vec<f64>>,
}

#[derive(Clone, Deserialize)]
struct Link {
    href: String,
    #[serde(default)]
    rel: String,
    #[serde(default, rename = "type")]
    media_type: String,
}

/// What a tileset's tiles are
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(isard_api, api(union, rename_all = "lowercase", module = "services"))]
pub enum OgcDataType {
    /// Images, for a raster layer
    #[default]
    Map,
    /// Vector tiles, a style's source
    Vector,
}

/// A tileset of OGC API - Tiles as isard reads its metadata
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OgcTileset {
    /// Its tiles' URL template, in `{z}`, `{x}`, `{y}`
    pub url: String,
    /// Its first and last levels (its limits', else 0 and 22)
    pub min_zoom: u32,
    /// Its last level
    pub max_zoom: u32,
    /// Whether its tiles are images or vector tiles
    pub data_type: OgcDataType,
    /// Its credits, when it says, reduced to text (`plain_text`)
    pub attribution: Option<String>,
    /// Where it is not in Web Mercator, its tile matrix set's URL (its `tiling-scheme` link)
    pub tiling_scheme: Option<String>,
    /// Its limits by matrix id (`tileMatrixSetLimits`): minimum column, row, maximum column, row
    pub limits: Vec<(String, [f64; 4])>,
}

/// An answer about tilesets: one tileset, or a list of them and the URL of the one taken
#[derive(Debug, PartialEq)]
pub enum TilesetAnswer {
    /// A tileset's metadata
    Tileset(OgcTileset),
    /// A list of tilesets: the URL of the one asked for
    Listed(String),
}

/// The tile matrix set every map reads without its definition
const WEB_MERCATOR_QUAD: &str = "WebMercatorQuad";

/// A tileset's metadata, or a list of tilesets (a collection's `…/tiles`), read from `asked`: of a list, the one in
/// `tile_matrix_set` (its id, `WorldCRS84Quad`, or its URI), else its Web Mercator one, else the first
///
/// # Errors
///
/// Not JSON of a tileset, no tileset in the set asked for, no URL template of its tiles, or not in Web Mercator without a
/// link to its tile matrix set
pub fn read_tileset(json: &[u8], asked: &str, tile_matrix_set: Option<&str>) -> Result<TilesetAnswer, ServiceError> {
    let answer: TilesetJson = serde_json::from_slice(json).map_err(|error| unreadable(asked, &error))?;

    if let Some(tilesets) = answer.tilesets {
        let listed = match tile_matrix_set {
            Some(id) => tilesets.iter().find(|t| t.is_in(id)),
            None => tilesets
                .iter()
                .find(|t| t.is_in(WEB_MERCATOR_QUAD))
                .or(tilesets.first()),
        };
        // Its own link (`self`), else the first that is not its tiling scheme's
        let links = listed.map(|t| t.links.as_slice()).unwrap_or_default();
        let link = links
            .iter()
            .find(|l| l.rel == "self")
            .or_else(|| links.iter().find(|l| !l.is_tiling_scheme()));

        return match link {
            Some(link) => Ok(TilesetAnswer::Listed(url::resolve(asked, &link.href))),
            None => Err(unreadable(
                asked,
                &format!("no tileset in {}", tile_matrix_set.unwrap_or("Web Mercator")),
            )),
        };
    }

    let tiles: Vec<&Link> = answer
        .links
        .iter()
        .filter(|l| l.rel == "item" && l.href.contains("{tileMatrix}"))
        .collect();
    let vector = tiles.iter().find(|l| {
        let media = l.media_type.to_ascii_lowercase();

        ["mapbox-vector-tile", "mvt", "pbf"].iter().any(|v| media.contains(v))
    });
    let image = tiles.iter().find(|l| l.media_type.starts_with("image/"));
    let data_type = if answer.data_type.as_deref() == Some("vector") || (vector.is_some() && image.is_none()) {
        OgcDataType::Vector
    } else {
        OgcDataType::Map
    };
    let link = match data_type {
        OgcDataType::Vector => vector,
        OgcDataType::Map => image,
    }
    .or(tiles.first())
    .ok_or_else(|| unreadable(asked, &"no URL template of its tiles"))?;
    let template = link
        .href
        .replace("{tileMatrix}", "{z}")
        .replace("{tileRow}", "{y}")
        .replace("{tileCol}", "{x}");
    let tiling_scheme = if answer.is_in(WEB_MERCATOR_QUAD) {
        None
    } else {
        let scheme = answer
            .links
            .iter()
            .find(|l| l.is_tiling_scheme())
            .ok_or_else(|| unreadable(asked, &"not in Web Mercator, and no link to its tile matrix set"))?;

        Some(url::resolve(asked, &scheme.href))
    };
    let levels: Vec<u32> = answer
        .tile_matrix_set_limits
        .iter()
        .filter_map(|l| l.tile_matrix.parse().ok())
        .collect();
    let limits = answer
        .tile_matrix_set_limits
        .iter()
        .filter_map(|l| {
            Some((
                l.tile_matrix.clone(),
                [l.min_tile_col?, l.min_tile_row?, l.max_tile_col?, l.max_tile_row?],
            ))
        })
        .collect();

    Ok(TilesetAnswer::Tileset(OgcTileset {
        url: url::resolve(asked, &template),
        min_zoom: levels.iter().copied().min().unwrap_or(0),
        max_zoom: levels.iter().copied().max().unwrap_or(22),
        data_type,
        attribution: answer.attribution.as_deref().map(plain_text),
        tiling_scheme,
        limits,
    }))
}

impl Link {
    /// Whether it links a tileset to its tile matrix set's definition
    fn is_tiling_scheme(&self) -> bool {
        self.rel.ends_with("tiling-scheme")
    }
}

/// A tileset's metadata, or a list of them, what isard reads of it
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TilesetJson {
    tilesets: Option<Vec<TilesetJson>>,
    data_type: Option<String>,
    attribution: Option<String>,
    #[serde(rename = "tileMatrixSetURI")]
    tile_matrix_set_uri: Option<String>,
    tile_matrix_set_id: Option<String>,
    /// Its id or URI, or the set itself written out (an object, read from its `tiling-scheme` link instead)
    #[serde(default, deserialize_with = "text_only")]
    tile_matrix_set: Option<String>,
    #[serde(default)]
    tile_matrix_set_limits: Vec<TileMatrixSetLimits>,
    #[serde(default)]
    links: Vec<Link>,
}

impl TilesetJson {
    /// Whether its grid is the tile matrix set `id` (its id, or the end of its URI)
    fn is_in(&self, id: &str) -> bool {
        let end = format!("/{}", id.to_ascii_lowercase());

        [
            &self.tile_matrix_set_uri,
            &self.tile_matrix_set_id,
            &self.tile_matrix_set,
        ]
        .into_iter()
        .flatten()
        .any(|t| t == id || t.to_ascii_lowercase().ends_with(&end))
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TileMatrixSetLimits {
    #[serde(deserialize_with = "text_or_number")]
    tile_matrix: String,
    min_tile_col: Option<f64>,
    min_tile_row: Option<f64>,
    max_tile_col: Option<f64>,
    max_tile_row: Option<f64>,
}

/// An id written as a text or as a number (`"3"`, `3`)
fn text_or_number<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    Ok(match serde_json::Value::deserialize(deserializer)? {
        serde_json::Value::String(text) => text,
        other => other.to_string(),
    })
}

/// A text, none for any other value (an object written in its place)
fn text_only<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Option<String>, D::Error> {
    Ok(match serde_json::Value::deserialize(deserializer)? {
        serde_json::Value::String(text) => Some(text),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_service_crs_list_and_a_missing_title() {
        let json = br##"{"crs":["A","B"],"collections":[{"id":"x","crs":["#/crs","C"],
            "extent":{"spatial":{"bbox":[[1,2,3,4,5,6]]}}}]}"##;
        let [c] = &parse(json, "https://a.org/collections?f=json").unwrap()[..] else {
            panic!("one")
        };

        assert_eq!(c.title, "x");
        assert_eq!(c.crs, ["A", "B", "C"]);
        assert_eq!(c.bounds, Some([1.0, 2.0, 4.0, 5.0]));
        assert_eq!(c.tiles, None);
    }

    #[test]
    fn a_listed_tileset_whose_tile_matrix_set_is_written_out() {
        let json = br#"{"tilesets":[{"tileMatrixSetId":"AdV_25832","tileMatrixSet":{"id":"AdV_25832"},
            "links":[{"rel":"self","href":"tiles/AdV_25832"}]}]}"#;

        let Ok(TilesetAnswer::Listed(url)) = read_tileset(json, "https://a.org/c/tiles", Some("AdV_25832")) else {
            panic!("listed")
        };
        assert_eq!(url, "https://a.org/c/tiles/AdV_25832");
    }

    #[test]
    fn a_tileset_s_credits_cannot_run_in_the_page() {
        let json = br#"{"tileMatrixSetId":"WebMercatorQuad","attribution":"IGN <img src=x onerror=alert(1)>&copy;",
            "links":[{"rel":"item","type":"image/png","href":"/t/{tileMatrix}/{tileRow}/{tileCol}"}]}"#;
        let TilesetAnswer::Tileset(tileset) = read_tileset(json, "https://a.org/tiles", None).unwrap() else {
            panic!("a tileset")
        };

        assert_eq!(tileset.attribution.as_deref(), Some("IGN &copy;"));
    }

    #[test]
    fn a_tileset_that_is_not_json_says_what_it_is_not() {
        let Err(ServiceError::Unreadable { why, .. }) = read_tileset(b"<html>", "https://a.org/c/tiles", None) else {
            panic!("unreadable")
        };

        assert!(why.contains("line 1 column 1"), "{why}");
    }

    #[test]
    fn a_landing_pages_query_is_kept_after_the_path() {
        assert_eq!(
            collections_url("https://a.org/ogc/"),
            "https://a.org/ogc/collections?f=json"
        );
        assert_eq!(
            collections_url("https://a.org/ogc?key=K"),
            "https://a.org/ogc/collections?key=K&f=json"
        );
        assert_eq!(
            collections_url("https://a.org/ogc?f=html&key=K"),
            "https://a.org/ogc/collections?key=K&f=json"
        );
    }

    #[test]
    fn a_malformed_collection_is_left_out_and_all_of_them_an_error() {
        let asked = "https://a.org/collections?f=json";
        let one = br#"{"collections":[{"title":"without an id"},{"id":"x"}]}"#;

        assert_eq!(
            parse(one, asked)
                .unwrap()
                .iter()
                .map(|c| c.id.as_str())
                .collect::<Vec<_>>(),
            ["x"]
        );
        assert!(parse(br#"{"collections":[{"title":"without an id"}]}"#, asked).is_err());
        assert!(parse(br#"{"collections":[]}"#, asked).is_ok_and(|c| c.is_empty()));
    }
}
