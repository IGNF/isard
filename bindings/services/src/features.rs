//! The features of a WFS and of OGC API - Features as GeoJSON, asked page by page (`isard_layers::feature_layers::
//! sources`): the module writes each request and reads from each page what it needs to choose the next one; the page
//! keeps the features of each page and gathers them at the end (`services/module.ts`, `featureCollection`), so that
//! no feature crosses into the module and back.

use crate::json;
use isard_layers::feature_layers::sources::{ogc_features, wfs};
use wasm_bindgen::prelude::*;

/// A step of a service asked page by page: the next pages (asked together) and the state their reads take again, or
/// what the gathered collection is
#[derive(serde::Serialize)]
#[serde(untagged)]
pub enum Pages {
    /// The next pages, and the state each one's read takes again
    Ask {
        /// Their URLs
        ask: Vec<String>,
        /// The state, as text
        carry: String,
    },
    /// The pages are all read
    Done {
        /// How to gather them
        done: Gathered,
    },
}

/// How the pages' features are gathered: `count` at most, each feature once by its id where pages may overlap
/// (`unique`), the collection naming `crs`
#[derive(serde::Serialize)]
pub struct Gathered {
    /// Pages may overlap (a WFS's, where the server's order shifts): each feature kept once by its id
    pub unique: bool,
    /// Features at most
    pub count: u32,
    /// The CRS of their coordinates, where asked in another than longitudes and latitudes
    #[serde(skip_serializing_if = "Option::is_none")]
    pub crs: Option<String>,
}

/// A failure of a read, as JavaScript sees it
fn unreadable(service: &str, why: &str) -> JsError {
    JsError::new(&format!("isard: {service}: {why}"))
}

/// What the WFS's reads carry: the request of the box, the features asked for at most, and whether the pages after the
/// first are asked
#[derive(serde::Serialize, serde::Deserialize)]
struct WfsAsked {
    type_name: String,
    bounds: [f64; 4],
    srs_name: Option<String>,
    limit: u32,
    later: bool,
}

impl WfsAsked {
    /// The request of `count` features from feature `start`
    fn page(&self, start: u32, count: u32) -> String {
        wfs::GetFeature {
            url: wfs::GEOPLATEFORME.to_owned(),
            type_name: self.type_name.clone(),
            bounds: self.bounds,
            srs_name: self.srs_name.clone(),
            count,
            start,
            params: Vec::new(),
        }
        .url()
    }

    fn done(&self) -> Pages {
        Pages::Done {
            done: Gathered {
                unique: true,
                count: self.limit,
                crs: self.srs_name.clone(),
            },
        }
    }
}

/// The error of a box that is not one
fn not_a_box() -> JsError {
    JsError::new("isard: a box is [west, south, east, north]")
}

/// The first request of the Géoplateforme's WFS features of a box: its first page
///
/// # Errors
///
/// The box is not four numbers
#[cfg_attr(isard_api, api(asks, module = "services"))]
#[wasm_bindgen(js_name = geoplateformeWfsUrls)]
pub fn geoplateforme_wfs_urls(
    type_name: &str,
    #[cfg_attr(isard_api, api(ts = "[west: number, south: number, east: number, north: number]"))] bbox: &[f64],
    #[cfg_attr(isard_api, api(option, default = "50_000"))] count: u32,
    #[cfg_attr(isard_api, api(option))] srs_name: Option<String>,
) -> Result<String, JsError> {
    let &[west, south, east, north] = bbox else {
        return Err(not_a_box());
    };
    let asked = WfsAsked {
        type_name: type_name.to_owned(),
        bounds: [west, south, east, north],
        srs_name,
        limit: count.max(1),
        later: false,
    };

    Ok(json(&Pages::Ask {
        ask: vec![asked.page(0, wfs::PAGE.min(asked.limit))],
        carry: json(&asked),
    }))
}

/// Features of the Géoplateforme's WFS in a box (west, south, east, north, degrees), as GeoJSON in longitudes and
/// latitudes: `await geoplateformeWfs('BDTOPO_V3:batiment', [2.41, 48.84, 2.43, 48.85])`. At most `count` features
/// (default 50 000), asked by pages of 5000: the first one tells how many there are, the others are asked together,
/// each feature kept once by its id. The type names are those of its capabilities (BD TOPO, ADMIN EXPRESS…). With
/// `srsName` (`'EPSG:2154'`), the features come in that CRS (the box stays in degrees), the collection naming it in its
/// `crs` member: the feature layers reproject it by themselves
///
/// # Errors
///
/// An answer is not a GeoJSON feature collection
#[cfg_attr(
    isard_api,
    api(
        function,
        entry = "geoplateforme",
        module = "services",
        name = "geoplateformeWfs",
        ask = "geoplateformeWfsUrls",
        pages,
        returns = "FeatureCollection<P>"
    )
)]
#[wasm_bindgen(js_name = readGeoplateformeWfs)]
pub fn read_geoplateforme_wfs(answer: &[u8], asked: &str, carry: &str) -> Result<String, JsError> {
    let mut state: WfsAsked =
        serde_json::from_str(carry).map_err(|_| JsError::new("isard: a WFS's request: not its state"))?;

    if state.later {
        return Ok(json(&state.done()));
    }

    let (first, matched) = wfs::read_first_page(answer).map_err(|why| unreadable(asked, &why))?;
    let next = wfs::next_pages(first, matched, state.limit);

    if next.is_empty() {
        return Ok(json(&state.done()));
    }

    let ask = next.iter().map(|&(start, count)| state.page(start, count)).collect();

    state.later = true;

    Ok(json(&Pages::Ask {
        ask,
        carry: json(&state),
    }))
}

/// What OGC API - Features' reads carry: the features asked for at most, read so far, and their CRS
#[derive(serde::Serialize, serde::Deserialize)]
struct OgcAsked {
    count: u32,
    read: u32,
    crs: Option<String>,
}

/// The first request of a collection's features of an OGC API - Features service: its first page
///
/// # Errors
///
/// The box is not four numbers
#[cfg_attr(isard_api, api(asks, module = "services"))]
#[wasm_bindgen(js_name = ogcFeaturesUrls)]
#[expect(
    clippy::too_many_arguments,
    reason = "the options of `ogcFeatures`, each from JavaScript"
)]
pub fn ogc_features_urls(
    url: &str,
    collection: &str,
    #[cfg_attr(
        isard_api,
        api(option, ts = "[west: number, south: number, east: number, north: number]")
    )]
    // Four numbers given as a list (the module copies them in as from a `Float64Array`)
    #[wasm_bindgen(unchecked_param_type = "number[] | undefined")]
    bbox: Option<Vec<f64>>,
    #[cfg_attr(isard_api, api(option))] filter: Option<String>,
    #[cfg_attr(isard_api, api(option, default = "'cql2-text'", ts = "'cql2-text' | 'cql2-json'"))] filter_lang: String,
    #[cfg_attr(isard_api, api(option))] crs: Option<String>,
    #[cfg_attr(isard_api, api(option))] properties: Option<Vec<String>>,
    #[cfg_attr(isard_api, api(option, default = "10_000"))] count: u32,
    #[cfg_attr(isard_api, api(option, default = "1000"))] page_size: u32,
) -> Result<String, JsError> {
    let bbox = bbox
        .map(|bbox| <[f64; 4]>::try_from(bbox).map_err(|_| not_a_box()))
        .transpose()?;
    let items = ogc_features::Items {
        url: url.to_owned(),
        collection: collection.to_owned(),
        bbox,
        filter,
        filter_lang,
        crs: crs.clone(),
        properties,
        count,
        page_size,
    };

    Ok(json(&Pages::Ask {
        ask: vec![items.url()],
        carry: json(&OgcAsked { count, read: 0, crs }),
    }))
}

/// Features of a collection of an OGC API - Features service as GeoJSON: `await ogcFeatures(url, 'buildings', { bbox,
/// filter: 'height > 30' })`, `url` the service's landing page. `bbox`: the box they meet (west, south, east, north,
/// degrees); `filter`: a CQL2 filter (Part 3), as text by default (`"hauteur > 30"`, `"S_INTERSECTS(geometry,
/// POINT(2.33 48.87))"`); `crs`: the CRS of their coordinates (Part 2), a URI (`'http://www.opengis.net/def/crs/EPSG/
/// 0/2154'`), the collection naming it in its `crs` member, the feature layers reprojecting it (default the server's,
/// CRS84); `properties`: those kept (default all). The pages (`pageSize` features each, default 1000) followed by their
/// `next` links until `count` features (default 10 000) or the last page
///
/// # Errors
///
/// A page is not a GeoJSON feature collection
#[cfg_attr(
    isard_api,
    api(
        function,
        module = "services",
        name = "ogcFeatures",
        ask = "ogcFeaturesUrls",
        pages,
        returns = "FeatureCollection<P>"
    )
)]
#[wasm_bindgen(js_name = readOgcFeatures)]
pub fn read_ogc_features(answer: &[u8], asked: &str, carry: &str) -> Result<String, JsError> {
    let mut state: OgcAsked =
        serde_json::from_str(carry).map_err(|_| JsError::new("isard: an OGC API's request: not its state"))?;
    let (count, next) = ogc_features::read_page(answer, asked).map_err(|why| JsError::new(&format!("isard: {why}")))?;

    state.read = state.read.saturating_add(count);

    Ok(json(&match next.filter(|_| state.read < state.count) {
        Some(next) => Pages::Ask {
            ask: vec![next],
            carry: json(&state),
        },
        None => Pages::Done {
            done: Gathered {
                unique: false,
                count: state.count,
                crs: state.crs,
            },
        },
    }))
}
