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

use isard_services::catalog::{ogc_api, wmts};
use isard_services::geocoding::GeocodedPlace;
use isard_services::geoplateforme as gp;
use isard_services::routing::{IsochroneQuery, Named, RouteQuery};
use std::cell::RefCell;
use wasm_bindgen::prelude::*;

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
fn json(value: &impl serde::Serialize) -> String {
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
        module = "services",
        name = "geoplateformeElevations",
        ask = "geoplateformeElevationsUrls",
        returns = "Float64Array"
    )
)]
#[wasm_bindgen(js_name = readElevations)]
pub fn read_elevations(answer: &[u8]) -> Result<Vec<f64>, JsError> {
    gp::read_elevations(answer).map_err(|why| unreadable("the Géoplateforme's altitudes", &why))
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
