//! An OGC API's collections (OGC API - Common, part 2: `/collections`): each one's id, title, extent, CRSs and where
//! its tiles are, as the service says them. Its features are read by `ogcFeatures` with its id, its tiles by `ogcTiles`
//! with its `tiles` URL.

use crate::{ServiceError, get_json, unreadable};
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

    Ok(read(answer, &asked))
}

/// The URL of a service's collections, from its landing page, in JSON
#[must_use]
pub fn collections_url(url: &str) -> String {
    format!("{}/collections?f=json", url.trim_end_matches('/'))
}

/// The collections of an answer of `/collections`, read from `asked`
///
/// # Errors
///
/// The answer is not JSON of a list of collections
pub fn parse(json: &[u8], asked: &str) -> Result<Vec<OgcCollection>, ServiceError> {
    let answer: Answer = serde_json::from_slice(json).map_err(|e| unreadable(asked, &e))?;

    Ok(read(answer, asked))
}

fn read(answer: Answer, asked: &str) -> Vec<OgcCollection> {
    answer
        .collections
        .into_iter()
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
        .collect()
}

/// An answer of `/collections`, what isard reads of it
#[derive(Deserialize)]
struct Answer {
    collections: Vec<Collection>,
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

#[derive(Deserialize)]
struct Link {
    href: String,
    #[serde(default)]
    rel: String,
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
}
