//! The services module (`isard_services_bg.wasm`): the SDK's remote services, the computations `isard-services`'.
//! A service is asked in three steps, the middle one the page's: the module writes its requests (`…Urls`), the page
//! downloads them with its own `fetch` and request rules, and the module reads each answer from its bytes (`read…`),
//! synchronously. What it reads crosses flat: numbers in one `Float64Array` and texts joined in one string
//! (`readTexts`), rebuilt into records by the SDK; a nested record (an isochrone, a catalog) as JSON. Loaded from its
//! file the first time a service is asked, or earlier when the page is idle (`packages/typescript/src/services/module.ts`).
//!
//! The SDK's functions are generated from the declarations here (`bun run api`, `scripts/build/api/targets/services.ts`):
//! a `read…` function declared `api(function, module = "services", name = …, ask = …, returns = …)` (`flat` where it returns numbers rebuilt into records, wasm-facade's) is the SDK's function
//! `name`, taking the parameters of its `ask` function (those marked `option` in its options, at their `default`).
//! A service of several requests in a row (`follows`: a list of tilesets, the one taken, its tile matrix set) asks with a
//! `Step` and reads each answer into the next `Step`, the state between two requests carried as text. A service of
//! features asked page by page (`pages`: a WFS, OGC API - Features, in `features`) asks its next pages together and
//! reads from each only what chooses the next ones; the page gathers the features of the pages.

use isard_layers::vector_tiles::regrid::Regrid;
use isard_layers::xyz::tile_matrix_set::{TileMatrix, TileMatrixSet};
use isard_services::catalog::ogc_api::{OgcDataType, OgcTileset, TilesetAnswer};
use isard_services::catalog::{ogc_api, wmts};
use isard_services::geocoding::GeocodedPlace;
use isard_services::geoplateforme as gp;
use isard_services::routing::{IsochroneQuery, Named, RouteQuery};
use std::cell::RefCell;
use wasm_bindgen::prelude::*;

mod features;

/// What separates the texts of a read in `readTexts`: the ASCII unit separator, never in a label
const TEXT_SEPARATOR: char = '\u{1f}';

thread_local! {
    /// The texts of the last read, joined
    static TEXTS: RefCell<String> = const { RefCell::new(String::new()) };
}

/// The texts of the last read (labels), joined by the unit separator (`\u001f`)
#[wasm_bindgen(js_name = readTexts)]
#[must_use]
pub fn read_texts() -> String {
    TEXTS.with(RefCell::take)
}

/// A failure of a read, as JavaScript sees it
fn unreadable(service: &str, why: &str) -> JsError {
    JsError::new(&format!("isard: {service}: {why}"))
}

/// A longitude and a latitude given as two numbers
fn lon_lat(numbers: &[f64]) -> Result<[f64; 2], JsError> {
    match numbers {
        [lon, lat] => Ok([*lon, *lat]),
        _ => Err(JsError::new("isard: a position is [longitude, latitude]")),
    }
}

/// A choice given by its name (`'pedestrian'`), an error naming the others for another
fn named<T: Named>(what: &str, name: &str) -> Result<T, JsError> {
    T::from_name(name).ok_or_else(|| {
        let names: Vec<&str> = T::NAMES.iter().map(|(_, n)| *n).collect();

        JsError::new(&format!("isard: no {what} {name}: {}", names.join(" or ")))
    })
}

/// Places as they cross: per place its longitude, latitude and kind (its place in `PlaceKind`), its label in the texts
fn places(places: Vec<GeocodedPlace>) -> Vec<f64> {
    let mut numbers = Vec::with_capacity(places.len() * 3);
    let mut texts = String::new();

    for (i, place) in places.into_iter().enumerate() {
        if i > 0 {
            texts.push(TEXT_SEPARATOR);
        }
        texts.push_str(&place.label);
        numbers.extend([place.lon_lat[0], place.lon_lat[1], f64::from(place.kind as u8)]);
    }
    TEXTS.with(|t| *t.borrow_mut() = texts);

    numbers
}

/// A record written as JSON, for those that nest (an isochrone, a catalog)
pub(crate) fn json(value: &impl serde::Serialize) -> String {
    serde_json::to_string(value).unwrap_or_default()
}

/// The request of a completion: none for a text under 3 characters
#[cfg_attr(isard_api, api(asks, module = "services"))]
#[wasm_bindgen(js_name = geoplateformeGeocodeUrls)]
#[must_use]
pub fn geoplateforme_geocode_urls(
    text: &str,
    #[cfg_attr(isard_api, api(option, default = "10"))] count: u32,
) -> Vec<String> {
    gp::completion_url(text, count).into_iter().collect()
}

/// Places of France matching `text` as it is typed, from the Géoplateforme's completion (addresses and place names,
/// no key), the best first: `await geoplateformeGeocode('10 rue de rivoli')`. None for a text under 3 characters,
/// nothing asked. `count`: at most this many
///
/// # Errors
///
/// The answer is not the completion's
#[cfg_attr(
    isard_api,
    api(
        function,
        entry = "geoplateforme",
        module = "services",
        name = "geoplateformeGeocode",
        ask = "geoplateformeGeocodeUrls",
        flat,
        texts = "readTexts",
        returns = "GeocodedPlace[]"
    )
)]
#[wasm_bindgen(js_name = readGeocode)]
pub fn read_geocode(answer: &[u8]) -> Result<Vec<f64>, JsError> {
    gp::read_completion(answer)
        .map(places)
        .map_err(|why| unreadable("the Géoplateforme's completion", &why))
}

/// The request of the places at a position
///
/// # Errors
///
/// Not a position
#[cfg_attr(isard_api, api(asks, module = "services"))]
#[wasm_bindgen(js_name = geoplateformeReverseGeocodeUrls)]
pub fn geoplateforme_reverse_geocode_urls(
    #[cfg_attr(isard_api, api(ts = "[lon: number, lat: number]"))] lon_lat: &[f64],
    #[cfg_attr(isard_api, api(option, default = "5"))] count: u32,
) -> Result<Vec<String>, JsError> {
    Ok(vec![gp::reverse_url(self::lon_lat(lon_lat)?, count)])
}

/// The places at a position from the Géoplateforme's reverse geocoding (addresses and points of interest, no key), the
/// nearest first: `await geoplateformeReverseGeocode([2.3522, 48.8566])`; none at sea. `count`: at most this many
///
/// # Errors
///
/// The answer is not the reverse geocoding's
#[cfg_attr(
    isard_api,
    api(
        function,
        entry = "geoplateforme",
        module = "services",
        name = "geoplateformeReverseGeocode",
        ask = "geoplateformeReverseGeocodeUrls",
        flat,
        texts = "readTexts",
        returns = "GeocodedPlace[]"
    )
)]
#[wasm_bindgen(js_name = readReverseGeocode)]
pub fn read_reverse_geocode(answer: &[u8]) -> Result<Vec<f64>, JsError> {
    gp::read_reverse(answer)
        .map(places)
        .map_err(|why| unreadable("the Géoplateforme's reverse geocoding", &why))
}

/// The request of a route
///
/// # Errors
///
/// Not a position, or an unknown profile or optimization
#[cfg_attr(isard_api, api(asks, module = "services"))]
#[wasm_bindgen(js_name = geoplateformeRouteUrls)]
pub fn geoplateforme_route_urls(
    #[cfg_attr(isard_api, api(ts = "[lon: number, lat: number]"))] start: &[f64],
    #[cfg_attr(isard_api, api(ts = "[lon: number, lat: number]"))] end: &[f64],
    #[cfg_attr(isard_api, api(option, default = "'car'", ts = "TravelProfile"))] profile: &str,
    #[cfg_attr(isard_api, api(option, default = "'fastest'", ts = "RouteOptimization"))] optimization: &str,
) -> Result<Vec<String>, JsError> {
    let query = RouteQuery {
        start: lon_lat(start)?,
        end: lon_lat(end)?,
        profile: named("profile", profile)?,
        optimization: named("optimization", optimization)?,
    };

    Ok(vec![gp::route_url(&query)])
}

/// A route of France on the BD TOPO, from the Géoplateforme (no key): `await geoplateformeRoute([2.35, 48.86],
/// [2.29, 48.86], { profile: 'pedestrian' })`, its line, length (metres), time (seconds) and box; undefined where no
/// road joins them. `profile`: by car or on foot; `optimization`: the fastest or the shortest
///
/// # Errors
///
/// The answer is not a route
#[cfg_attr(
    isard_api,
    api(
        function,
        entry = "geoplateforme",
        module = "services",
        name = "geoplateformeRoute",
        ask = "geoplateformeRouteUrls",
        flat,
        returns = "Route | undefined"
    )
)]
#[wasm_bindgen(js_name = readRoute)]
pub fn read_route(answer: &[u8]) -> Result<Vec<f64>, JsError> {
    let route = gp::read_route(answer).map_err(|why| unreadable("the Géoplateforme's route", &why))?;
    // Its numbers, then its line
    let mut numbers = Vec::with_capacity(6 + route.path.len() * 2);

    numbers.extend([route.distance, route.duration]);
    numbers.extend(route.bounds);
    numbers.extend(route.path.as_flattened());

    Ok(numbers)
}

/// The request of an isochrone
///
/// # Errors
///
/// Not a position, or an unknown profile, cost or direction
#[cfg_attr(isard_api, api(asks, module = "services"))]
#[wasm_bindgen(js_name = geoplateformeIsochroneUrls)]
pub fn geoplateforme_isochrone_urls(
    #[cfg_attr(isard_api, api(ts = "[lon: number, lat: number]"))] point: &[f64],
    value: f64,
    #[cfg_attr(isard_api, api(option, default = "'car'", ts = "TravelProfile"))] profile: &str,
    #[cfg_attr(isard_api, api(option, default = "'time'", ts = "IsochroneCost"))] cost: &str,
    #[cfg_attr(isard_api, api(option, default = "'departure'", ts = "IsochroneDirection"))] direction: &str,
) -> Result<Vec<String>, JsError> {
    let query = IsochroneQuery {
        point: lon_lat(point)?,
        profile: named("profile", profile)?,
        cost: named("cost", cost)?,
        value,
        direction: named("direction", direction)?,
    };

    Ok(vec![gp::isochrone_url(&query)])
}

/// The area of France reached from a place within a time or a distance on the BD TOPO, from the Géoplateforme (no
/// key): `await geoplateformeIsochrone([2.35, 48.86], 600)`: within 10 minutes by car; undefined far from any road.
/// `value`: seconds, or metres with `cost: 'distance'`; `direction: 'arrival'`: the area from where the place is
/// reached
///
/// # Errors
///
/// The answer is not an area
#[cfg_attr(
    isard_api,
    api(
        function,
        entry = "geoplateforme",
        module = "services",
        name = "geoplateformeIsochrone",
        ask = "geoplateformeIsochroneUrls",
        returns = "Isochrone | undefined"
    )
)]
#[wasm_bindgen(js_name = readIsochrone)]
pub fn read_isochrone(answer: &[u8]) -> Result<String, JsError> {
    gp::read_isochrone(answer)
        .map(|area| json(&area))
        .map_err(|why| unreadable("the Géoplateforme's isochrone", &why))
}

/// The requests of the altitudes at points, 150 points each
#[cfg_attr(isard_api, api(asks, module = "services"))]
#[wasm_bindgen(js_name = geoplateformeElevationsUrls)]
#[must_use]
pub fn geoplateforme_elevations_urls(
    #[cfg_attr(isard_api, api(ts = "ArrayLike<number>"))] lon_lat: &[f64],
) -> Vec<String> {
    gp::elevation_urls(lon_lat)
}

/// The ground's altitudes (metres) at points, from the Géoplateforme (the RGE ALTI over France, a world model
/// beyond; no key), without loading any tile: `await geoplateformeElevations([6.8652, 45.8326, 2.3522, 48.8566])`.
/// `lonLat`: longitudes and latitudes interleaved; one altitude per point, NaN where there is none (the sea); 150
/// points a request
///
/// # Errors
///
/// The answer is not a list of altitudes
#[cfg_attr(
    isard_api,
    api(
        function,
        entry = "geoplateforme",
        module = "services",
        name = "geoplateformeElevations",
        ask = "geoplateformeElevationsUrls",
        returns = "Float64Array"
    )
)]
#[wasm_bindgen(js_name = readElevations)]
pub fn read_elevations(answer: &[u8], asked: &str) -> Result<Vec<f64>, JsError> {
    gp::read_elevations(answer, asked).map_err(|why| unreadable("the Géoplateforme's altitudes", &why))
}

/// The request of a WMTS's capabilities: the URL given
#[cfg_attr(isard_api, api(asks, module = "services"))]
#[wasm_bindgen(js_name = wmtsCapabilitiesUrls)]
#[must_use]
pub fn wmts_capabilities_urls(url: &str) -> Vec<String> {
    vec![url.to_owned()]
}

/// A WMTS's capabilities from their URL (its `GetCapabilities` request): its layers, their formats, styles, extent and
/// tile matrix sets with their limits, and those sets' matrices, as the document says them:
/// `await wmtsCapabilities('https://data.geopf.fr/wmts?SERVICE=WMTS&REQUEST=GetCapabilities')`
///
/// # Errors
///
/// The document is not XML
#[cfg_attr(
    isard_api,
    api(
        function,
        module = "services",
        name = "wmtsCapabilities",
        ask = "wmtsCapabilitiesUrls",
        returns = "WmtsCapabilities"
    )
)]
#[wasm_bindgen(js_name = readWmtsCapabilities)]
pub fn read_wmts_capabilities(answer: &[u8]) -> Result<String, JsError> {
    wmts::read(answer)
        .map(|capabilities| json(&capabilities))
        .map_err(|why| unreadable("WMTS capabilities", &why))
}

/// A WMTS's capabilities from their document, read as `wmtsCapabilities` reads them
///
/// # Errors
///
/// The document is not XML
#[cfg_attr(
    isard_api,
    api(
        function,
        module = "services",
        name = "parseWmtsCapabilities",
        returns = "WmtsCapabilities"
    )
)]
#[wasm_bindgen(js_name = parseWmtsCapabilities)]
pub fn parse_wmts_capabilities(xml: &str) -> Result<String, JsError> {
    read_wmts_capabilities(xml.as_bytes())
}

/// The request of an OGC API's collections: its landing page's `/collections`, in JSON
#[cfg_attr(isard_api, api(asks, module = "services"))]
#[wasm_bindgen(js_name = ogcCollectionsUrls)]
#[must_use]
pub fn ogc_collections_urls(url: &str) -> Vec<String> {
    vec![ogc_api::collections_url(url)]
}

/// The collections of an OGC API service (`url` its landing page): their ids, titles, extents, CRSs and their tilesets'
/// URL: `await ogcCollections('https://ogc-api.nrw.de/lika/v1')`; a collection's features are `ogcFeatures(url, id)`,
/// its tiles `ogcTiles(tiles)`
///
/// # Errors
///
/// The answer is not a list of collections
#[cfg_attr(
    isard_api,
    api(
        function,
        module = "services",
        name = "ogcCollections",
        ask = "ogcCollectionsUrls",
        returns = "OgcCollection[]"
    )
)]
#[wasm_bindgen(js_name = readOgcCollections)]
pub fn read_ogc_collections(answer: &[u8], asked: &str) -> Result<String, JsError> {
    ogc_api::parse(answer, asked)
        .map(|collections| json(&collections))
        .map_err(|e| JsError::new(&format!("isard: {e}")))
}

/// A step of a service of several requests: the next request and the state its read takes again, or the result
#[derive(serde::Serialize)]
#[serde(untagged)]
pub enum Step<T> {
    /// The next request, and the state its read takes again
    Ask {
        /// Its URL
        ask: String,
        /// The state, as text
        carry: String,
    },
    /// The result
    Done {
        /// What the service gives
        done: T,
    },
}

/// A step written as JSON
fn step<T: serde::Serialize>(step: &Step<T>) -> String {
    json(step)
}

/// The tile matrix set of `layer` in a WMTS's capabilities: its set `matrix_set` (default the layer's first), its
/// matrices restricted to the layer's limits, its extent
///
/// # Errors
///
/// The layer or the set is missing
pub fn wmts_grid(
    capabilities: &wmts::WmtsCapabilities,
    layer: &str,
    matrix_set: Option<&str>,
) -> Result<TileMatrixSet, String> {
    let entry = capabilities
        .layers
        .iter()
        .find(|l| l.identifier == layer)
        .ok_or_else(|| format!("isard: no WMTS layer {layer}"))?;
    let link = match matrix_set {
        Some(name) => entry.links.iter().find(|l| l.matrix_set == name),
        None => entry.links.first(),
    };
    let set = link.and_then(|link| {
        capabilities
            .matrix_sets
            .iter()
            .find(|s| s.identifier == link.matrix_set)
    });
    let (Some(link), Some(set)) = (link, set) else {
        return Err(format!(
            "isard: no tile matrix set {} for the WMTS layer {layer}",
            matrix_set.unwrap_or("")
        ));
    };
    let matrices = set
        .matrices
        .iter()
        .map(|m| TileMatrix {
            tile_width: m.tile_width.unwrap_or(256.0),
            tile_height: m.tile_height.unwrap_or(256.0),
            matrix_width: m.matrix_width,
            matrix_height: m.matrix_height,
            ..TileMatrix::from_wmts(&m.identifier, &set.crs, m.scale_denominator, m.top_left)
        })
        .collect();
    let limits: Vec<_> = link
        .limits
        .iter()
        .map(|l| (l.matrix.clone(), [l.min_col, l.min_row, l.max_col, l.max_row]))
        .collect();
    let grid = TileMatrixSet {
        crs: set.crs.clone(),
        matrices,
        bounds: entry.bounds,
        name: Some(set.identifier.clone()),
    };

    Ok(grid.limited_to(&limits))
}

/// What a WMTS grid's read carries from its request: the layer and its set
#[derive(serde::Serialize, serde::Deserialize)]
struct WmtsGridAsked {
    layer: String,
    matrix_set: Option<String>,
}

/// The request of a WMTS layer's tile matrix set: its capabilities
#[cfg_attr(isard_api, api(asks, module = "services"))]
#[wasm_bindgen(js_name = wmtsGridUrls)]
#[must_use]
pub fn wmts_grid_urls(
    capabilities: &str,
    layer: &str,
    #[cfg_attr(isard_api, api(option))] matrix_set: Option<String>,
) -> String {
    let carry = json(&WmtsGridAsked {
        layer: layer.to_owned(),
        matrix_set,
    });

    step::<()>(&Step::Ask {
        ask: capabilities.to_owned(),
        carry,
    })
}

/// The tile matrix set of a WMTS layer, from the service's capabilities at `capabilities`, for `addRaster`:
/// `await wmtsGrid('https://…/wmts?SERVICE=WMTS&REQUEST=GetCapabilities', 'LAYER', { matrixSet: 'SET' })`; its
/// matrices those the layer has, with its limits and extent. The raster's URL writes the matrix set, {z} for the
/// matrix, {x} and {y} for the column and the row. `matrixSet`: default the layer's first
///
/// # Errors
///
/// The document is not XML, or the layer or the set is missing
#[cfg_attr(
    isard_api,
    api(
        function,
        entry = "projections",
        module = "services",
        name = "wmtsGrid",
        ask = "wmtsGridUrls",
        follows,
        returns = "TileMatrixSet"
    )
)]
#[wasm_bindgen(js_name = readWmtsGrid)]
pub fn read_wmts_grid(answer: &[u8], asked: &str, carry: &str) -> Result<String, JsError> {
    let WmtsGridAsked { layer, matrix_set } =
        serde_json::from_str(carry).map_err(|_| unreadable("a WMTS grid's request", "not its state"))?;
    let capabilities = wmts::read(answer).map_err(|why| unreadable(asked, &why))?;
    let grid = wmts_grid(&capabilities, &layer, matrix_set.as_deref()).map_err(|e| JsError::new(&e))?;

    Ok(step(&Step::Done { done: grid }))
}

/// The tile matrix set of `layer` in the WMTS capabilities document `xml`, read as `wmtsGrid` reads them
///
/// # Errors
///
/// The document is not XML, or the layer or the set is missing
#[cfg_attr(
    isard_api,
    api(
        function,
        entry = "projections",
        module = "services",
        name = "parseWmtsGrid",
        returns = "TileMatrixSet"
    )
)]
#[wasm_bindgen(js_name = parseWmtsGrid)]
#[expect(clippy::needless_pass_by_value, reason = "wasm-bindgen takes an optional text owned")]
pub fn parse_wmts_grid(
    xml: &str,
    layer: &str,
    #[cfg_attr(isard_api, api(option))] matrix_set: Option<String>,
) -> Result<String, JsError> {
    let capabilities = wmts::read(xml.as_bytes()).map_err(|why| unreadable("WMTS capabilities", &why))?;

    wmts_grid(&capabilities, layer, matrix_set.as_deref())
        .map(|grid| json(&grid))
        .map_err(|e| JsError::new(&e))
}

/// The tile matrix set of an OGC 2D Tile Matrix Set in JSON (17-083r4), for `addRaster({ url, grid })`
///
/// # Errors
///
/// Not a tile matrix set, no CRS named, a matrix whose origin is not its top-left corner or whose rows coalesce tiles
#[cfg_attr(
    isard_api,
    api(
        function,
        entry = "projections",
        module = "services",
        name = "parseTileMatrixSet",
        returns = "TileMatrixSet"
    )
)]
#[wasm_bindgen(js_name = parseTileMatrixSet)]
pub fn parse_tile_matrix_set(json: &str) -> Result<String, JsError> {
    TileMatrixSet::from_ogc_json(json.as_bytes())
        .map(|set| self::json(&set))
        .map_err(|e| JsError::new(&e))
}

/// A vector tileset in another grid than Web Mercator as the Web Mercator tiles the map makes of it
/// (`isard_layers::vector_tiles::regrid`): what a style's source takes
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(isard_api, api(record, module = "services"))]
pub struct OgcRegriddedTiles {
    /// Their URL template, in the `{z}`, `{x}`, `{y}` of Web Mercator: it names the tileset's own template and its
    /// grid for whoever reads the tiles (the map's workers)
    pub url: String,
    /// The first map zoom its matrices span
    pub min_zoom: u32,
    /// The last map zoom its matrices span
    pub max_zoom: u32,
}

impl OgcRegriddedTiles {
    /// Those of the tileset of tiles at `tiles` in `grid`; none where the grid's CRS is not one built into isard
    fn of(tiles: &str, grid: &TileMatrixSet) -> Option<Self> {
        let (min_zoom, max_zoom) = Regrid::new(tiles, grid).ok()?.zooms();

        Some(Self {
            url: Regrid::template(tiles, grid).ok()?,
            min_zoom: u32::from(min_zoom),
            max_zoom: u32::from(max_zoom),
        })
    }
}

/// A tileset of OGC API - Tiles as `ogcTiles` gives it
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(isard_api, api(record, module = "services"))]
pub struct OgcTiles {
    /// Its tiles' URL template, in `{z}`, `{x}`, `{y}`
    pub url: String,
    /// Its first level (its limits', else 0)
    pub min_zoom: u32,
    /// Its last level (its limits', else 22)
    pub max_zoom: u32,
    /// Whether its tiles are images (`'map'`) or vector tiles (`'vector'`)
    pub data_type: OgcDataType,
    /// Its credits, when it says
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attribution: Option<String>,
    /// In another grid than Web Mercator, that grid (its matrices restricted to the tileset's limits)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grid: Option<TileMatrixSet>,
    /// Vector tiles in another grid, as Web Mercator tiles; none where the grid's CRS is not one built into isard
    #[serde(skip_serializing_if = "Option::is_none")]
    pub regridded: Option<OgcRegriddedTiles>,
}

/// A raster layer's options from a map tileset of OGC API - Tiles, as `ogcMapTiles` gives them
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(isard_api, api(record, module = "services"))]
pub struct OgcMapTiles {
    /// Its tiles' URL template, in `{z}`, `{x}`, `{y}`
    pub url: String,
    /// Its first level, in Web Mercator (in another grid, the map's zooms those its matrices span)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_zoom: Option<u32>,
    /// Its last level, in Web Mercator
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_zoom: Option<u32>,
    /// Its credits, when it says
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attribution: Option<String>,
    /// In another grid than Web Mercator, that grid, reprojected by the map
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grid: Option<TileMatrixSet>,
}

/// What an OGC tileset's reads carry from one request to the next: the URL given, the set asked for, the credits given
/// for a raster layer, and once its metadata is read where it is not in Web Mercator, the tileset whose tile matrix set
/// is asked
#[derive(serde::Serialize, serde::Deserialize)]
struct OgcTilesAsked {
    url: String,
    tile_matrix_set: Option<String>,
    attribution: Option<String>,
    tileset: Option<OgcTileset>,
}

/// The tileset of an OGC tileset's answers, with its grid: the next step where another request is needed
///
/// # Errors
///
/// As `ogcTiles`
pub fn ogc_tiles_step(answer: &[u8], asked: &str, carry: &str) -> Result<Result<OgcTiles, Step<()>>, String> {
    let state: OgcTilesAsked =
        serde_json::from_str(carry).map_err(|_| "isard: an OGC tileset's request: not its state".to_owned())?;
    // The next request, carrying the URL given and, past a list, no choice of set
    let next = |ask: String, tileset: Option<OgcTileset>| {
        let carry = json(&OgcTilesAsked {
            url: state.url.clone(),
            tile_matrix_set: None,
            attribution: state.attribution.clone(),
            tileset,
        });

        Ok(Err(Step::Ask { ask, carry }))
    };

    // Its tile matrix set, once its metadata is read
    if let Some(tileset) = state.tileset.clone() {
        let grid = TileMatrixSet::from_ogc_json(answer)?;

        return Ok(Ok(tiles_of(tileset, Some(grid))));
    }

    match ogc_api::read_tileset(answer, asked, state.tile_matrix_set.as_deref()).map_err(|e| format!("isard: {e}"))? {
        // The one listed, read without the choice
        TilesetAnswer::Listed(url) => next(url, None),
        TilesetAnswer::Tileset(tileset) => match tileset.tiling_scheme.clone() {
            Some(scheme) => next(scheme, Some(tileset)),
            None => Ok(Ok(tiles_of(tileset, None))),
        },
    }
}

/// A tileset as `ogcTiles` gives it, with its grid restricted to its limits
fn tiles_of(tileset: OgcTileset, grid: Option<TileMatrixSet>) -> OgcTiles {
    let grid = grid.map(|g| g.limited_to(&tileset.limits));
    let regridded = grid
        .as_ref()
        .filter(|_| matches!(tileset.data_type, OgcDataType::Vector))
        .and_then(|grid| OgcRegriddedTiles::of(&tileset.url, grid));

    OgcTiles {
        grid,
        regridded,
        url: tileset.url,
        min_zoom: tileset.min_zoom,
        max_zoom: tileset.max_zoom,
        data_type: tileset.data_type,
        attribution: tileset.attribution,
    }
}

/// The request of an OGC API - Tiles tileset: the URL given
#[cfg_attr(isard_api, api(asks, module = "services"))]
#[wasm_bindgen(js_name = ogcTilesUrls)]
#[must_use]
pub fn ogc_tiles_urls(url: &str, #[cfg_attr(isard_api, api(option))] tile_matrix_set: Option<String>) -> String {
    first_tiles_step(url, tile_matrix_set, None)
}

/// The first request of an OGC tileset, the state its read takes
fn first_tiles_step(url: &str, tile_matrix_set: Option<String>, attribution: Option<String>) -> String {
    let carry = json(&OgcTilesAsked {
        url: url.to_owned(),
        tile_matrix_set,
        attribution,
        tileset: None,
    });

    step::<()>(&Step::Ask {
        ask: url.to_owned(),
        carry,
    })
}

/// The request of an OGC API - Tiles map tileset: the URL given, the credits to give the raster layer kept
#[cfg_attr(isard_api, api(asks, module = "services"))]
#[wasm_bindgen(js_name = ogcMapTilesUrls)]
#[must_use]
pub fn ogc_map_tiles_urls(
    url: &str,
    #[cfg_attr(isard_api, api(option))] tile_matrix_set: Option<String>,
    #[cfg_attr(isard_api, api(option))] attribution: Option<String>,
) -> String {
    first_tiles_step(url, tile_matrix_set, attribution)
}

/// A tileset of OGC API - Tiles read from its metadata (`…/tiles/WebMercatorQuad`, or the list of a collection's
/// tilesets `…/tiles`, the one in `tileMatrixSet` taken, else its Web Mercator one, else the first): its tiles' URL
/// template, its levels, its kind, its credits. In another grid than Web Mercator, its tile matrix set read from its
/// `tiling-scheme` link: the grid its tiles are reprojected from. `tileMatrixSet`: its id (`'WorldCRS84Quad'`) or URI
///
/// # Errors
///
/// Not a tileset, no tileset in the set asked for, no URL template of its tiles, or not in Web Mercator without a
/// readable tile matrix set
#[cfg_attr(
    isard_api,
    api(
        function,
        module = "services",
        name = "ogcTiles",
        ask = "ogcTilesUrls",
        follows,
        returns = "OgcTiles"
    )
)]
#[wasm_bindgen(js_name = readOgcTiles)]
pub fn read_ogc_tiles(answer: &[u8], asked: &str, carry: &str) -> Result<String, JsError> {
    Ok(
        match ogc_tiles_step(answer, asked, carry).map_err(|e| JsError::new(&e))? {
            Ok(done) => step(&Step::Done { done }),
            Err(next) => step(&next),
        },
    )
}

/// A raster layer's options from an OGC API - Tiles map tileset (`ogcTiles`), its URL, levels and credits:
/// `map.addRaster(await ogcMapTiles(url, { attribution: '© …' }))`, the layer's other options added to them
/// (`{ ...(await ogcMapTiles(url)), opacity: 0.5 }`); in another grid than Web Mercator, with that grid (`grid`),
/// reprojected by the map. `attribution`: the credits shown, default the tileset's
///
/// # Errors
///
/// As `ogcTiles`, or the tileset is vector tiles (a style's source, `ogcSource`)
#[cfg_attr(
    isard_api,
    api(
        function,
        module = "services",
        name = "ogcMapTiles",
        ask = "ogcMapTilesUrls",
        follows,
        returns = "OgcMapTiles"
    )
)]
#[wasm_bindgen(js_name = readOgcMapTiles)]
pub fn read_ogc_map_tiles(answer: &[u8], asked: &str, carry: &str) -> Result<String, JsError> {
    let tiles = match ogc_tiles_step(answer, asked, carry).map_err(|e| JsError::new(&e))? {
        Ok(tiles) => tiles,
        Err(next) => return Ok(step(&next)),
    };

    map_tiles(tiles, carry)
        .map(|done| step(&Step::Done { done }))
        .map_err(|e| JsError::new(&e))
}

/// A map tileset as a raster layer's options, the credits given first
///
/// # Errors
///
/// The tileset is vector tiles
pub fn map_tiles(tiles: OgcTiles, carry: &str) -> Result<OgcMapTiles, String> {
    let state: Option<OgcTilesAsked> = serde_json::from_str(carry).ok();
    let (url, attribution) = state.map(|s| (s.url, s.attribution)).unwrap_or_default();

    if tiles.data_type == OgcDataType::Vector {
        return Err(format!("isard: {url}: vector tiles, a style's source (ogcSource)"));
    }
    // In another grid, the map's zooms those its matrices span
    let web_mercator = tiles.grid.is_none();

    Ok(OgcMapTiles {
        url: tiles.url,
        min_zoom: web_mercator.then_some(tiles.min_zoom),
        max_zoom: web_mercator.then_some(tiles.max_zoom),
        attribution: attribution.or(tiles.attribution),
        grid: tiles.grid,
    })
}
