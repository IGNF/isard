//! The IGN Géoplateforme's services (France; open, no key), the default implementations of the traits of this crate:
//! its completion and reverse geocoding (`/geocodage`), its routes and isochrones on the BD TOPO (`/navigation`), its
//! altitudes (`/altimetrie`, the RGE ALTI and the world's beyond).
//!
//! Each request is written by a function of its own (`completion_url`, `route_url`…) and each answer read by another
//! (`read_completion`, `read_route`…), from its bytes: the traits' methods call them around the `Fetch` port, the
//! SDK's module around the page's `fetch` (`bindings/services`), the benchmark on the recorded answers.

use crate::elevation::Elevation;
use crate::geocoding::{GeocodedPlace, Geocoder, PlaceKind, ReverseGeocoder};
use crate::routing::{Isochrone, IsochroneQuery, Named, Route, RouteQuery, Router};
use crate::{ServiceError, get, unreadable};
use isard_system::Fetch;
use isard_system::url::component as query_value;
use serde::de::{self, IgnoredAny, IntoDeserializer, MapAccess, SeqAccess, Visitor, value};
use serde::{Deserialize, Deserializer};
use std::marker::PhantomData;

/// Where the Géoplateforme answers
pub const GEOPLATEFORME: &str = "https://data.geopf.fr";

/// The shortest text the completion is asked for: under it, no request and no place
pub const COMPLETION_MIN_CHARS: usize = 3;

/// Points asked in one request of altitudes: their longitudes and latitudes in its URL (some 3.6 KB for 150), within
/// what servers take of a URL (8 KB at least)
pub const ELEVATION_POINTS_PER_REQUEST: usize = 150;

/// The altitude the Géoplateforme gives where it has none (the sea, outside its coverage)
const NO_ELEVATION: f64 = -99999.0;

/// The Géoplateforme's services, asked through `fetch`
#[derive(Clone, Debug)]
pub struct Geoplateforme<F> {
    fetch: F,
}

impl<F: Fetch<Body = Vec<u8>>> Geoplateforme<F> {
    /// Its services, asked through `fetch`
    pub const fn new(fetch: F) -> Self {
        Self { fetch }
    }

    /// What it asks through (the catalogs' functions take it too)
    pub const fn fetch(&self) -> &F {
        &self.fetch
    }

    /// The answer at `url` read by `read`, None when there is nothing there
    async fn answer<T>(
        &self,
        url: &str,
        read: impl FnOnce(&[u8]) -> Result<T, String>,
    ) -> Result<Option<T>, ServiceError> {
        let Some(body) = get(&self.fetch, url).await? else {
            return Ok(None);
        };

        read(&body).map(Some).map_err(|why| unreadable(url, &why))
    }
}

/// The URL of the completion of `text`, at most `count` places, addresses and place names; none for a text under
/// `COMPLETION_MIN_CHARS` characters (nothing asked)
#[must_use]
pub fn completion_url(text: &str, count: u32) -> Option<String> {
    (text.trim().chars().count() >= COMPLETION_MIN_CHARS).then(|| {
        format!(
            "{GEOPLATEFORME}/geocodage/completion?text={}&type=StreetAddress,PositionOfInterest&maximumResponses={count}",
            query_value(text)
        )
    })
}

/// The URL of the places at `lon_lat`, addresses and points of interest, at most `count`
#[must_use]
pub fn reverse_url([lon, lat]: [f64; 2], count: u32) -> String {
    format!("{GEOPLATEFORME}/geocodage/reverse?lon={lon}&lat={lat}&index=address,poi&limit={count}")
}

/// The URL of a route on the BD TOPO (`bdtopo-osrm`), its line in GeoJSON and its box, no steps
#[must_use]
pub fn route_url(query: &RouteQuery) -> String {
    let [x0, y0] = query.start;
    let [x1, y1] = query.end;
    let profile = query.profile.name();
    let optimization = query.optimization.name();

    format!(
        "{GEOPLATEFORME}/navigation/itineraire?resource=bdtopo-osrm&profile={profile}&optimization={optimization}\
         &start={x0},{y0}&end={x1},{y1}&geometryFormat=geojson&getSteps=false&getBbox=true"
    )
}

/// The URL of an isochrone on the BD TOPO (`bdtopo-valhalla`), its area in GeoJSON
#[must_use]
pub fn isochrone_url(query: &IsochroneQuery) -> String {
    let [x, y] = query.point;
    let (profile, cost, direction) = (query.profile.name(), query.cost.name(), query.direction.name());
    let value = query.value;

    format!(
        "{GEOPLATEFORME}/navigation/isochrone?resource=bdtopo-valhalla&profile={profile}&costType={cost}\
         &costValue={value}&direction={direction}&point={x},{y}&geometryFormat=geojson"
    )
}

/// The URLs of the altitudes at `lon_lat` (interleaved), `ELEVATION_POINTS_PER_REQUEST` points each
#[must_use]
pub fn elevation_urls(lon_lat: &[f64]) -> Vec<String> {
    lon_lat
        .chunks(ELEVATION_POINTS_PER_REQUEST * 2)
        .map(elevation_url)
        .collect()
}

/// The URL of the altitudes at `lon_lat` (interleaved), on the RGE ALTI and the world's model beyond
fn elevation_url(lon_lat: &[f64]) -> String {
    let join = |first: usize| {
        lon_lat
            .iter()
            .skip(first)
            .step_by(2)
            .map(f64::to_string)
            .collect::<Vec<_>>()
            .join("%7C")
    };

    format!(
        "{GEOPLATEFORME}/altimetrie/1.0/calcul/alti/rest/elevation.json?resource=ign_rge_alti_wld&zonly=true\
         &lon={}&lat={}",
        join(0),
        join(1)
    )
}

impl<F: Fetch<Body = Vec<u8>>> Geocoder for Geoplateforme<F> {
    /// Places of France matching `text` as it is typed, addresses and place names, the best first; none for a text
    /// under 3 characters (nothing asked)
    async fn geocode(&self, text: &str, count: u32) -> Result<Vec<GeocodedPlace>, ServiceError> {
        let Some(url) = completion_url(text, count) else {
            return Ok(Vec::new());
        };

        Ok(self.answer(&url, read_completion).await?.unwrap_or_default())
    }
}

impl<F: Fetch<Body = Vec<u8>>> ReverseGeocoder for Geoplateforme<F> {
    /// Addresses and points of interest at `lon_lat`, the nearest first
    async fn reverse(&self, lon_lat: [f64; 2], count: u32) -> Result<Vec<GeocodedPlace>, ServiceError> {
        Ok(self
            .answer(&reverse_url(lon_lat, count), read_reverse)
            .await?
            .unwrap_or_default())
    }
}

impl<F: Fetch<Body = Vec<u8>>> Router for Geoplateforme<F> {
    async fn route(&self, query: &RouteQuery) -> Result<Option<Route>, ServiceError> {
        self.answer(&route_url(query), read_route).await
    }

    async fn isochrone(&self, query: &IsochroneQuery) -> Result<Option<Isochrone>, ServiceError> {
        self.answer(&isochrone_url(query), read_isochrone).await
    }
}

impl<F: Fetch<Body = Vec<u8>>> Elevation for Geoplateforme<F> {
    /// The altitudes at the points, `ELEVATION_POINTS_PER_REQUEST` per request, one request after the other
    async fn elevations(&self, lon_lat: &[f64]) -> Result<Vec<f64>, ServiceError> {
        let mut heights = Vec::with_capacity(lon_lat.len() / 2);

        for url in elevation_urls(lon_lat) {
            let answer = self.answer(&url, |json| read_elevations(json, &url)).await?;

            heights.extend(answer.ok_or(ServiceError::Missing { url })?);
        }

        Ok(heights)
    }
}

// ── The answers, what is read of them

/// An answer of the completion
#[derive(Deserialize)]
struct Completion {
    #[serde(default)]
    results: Vec<Lenient<Completed>>,
}

/// A result of the completion, what is read of it, each field where it is of its type
#[derive(Default, Deserialize)]
#[serde(default)]
struct Completed {
    fulltext: Lenient<String>,
    x: Lenient<f64>,
    y: Lenient<f64>,
    kind: Lenient<String>,
}

/// The places of a completion's answer, the malformed results left out (no label, no position, not an object); a
/// street, a house number or a street address is an address, the rest a place name
///
/// # Errors
///
/// Not JSON
pub fn read_completion(json: &[u8]) -> Result<Vec<GeocodedPlace>, String> {
    let answer: Completion = serde_json::from_slice(json).map_err(|e| e.to_string())?;

    Ok(answer
        .results
        .into_iter()
        .filter_map(|r| {
            let r = r.0?;
            let (label, x, y) = (r.fulltext.0?, r.x.0?, r.y.0?);

            (x.is_finite() && y.is_finite()).then_some(GeocodedPlace {
                kind: match r.kind.0.as_deref() {
                    Some("StreetAddress" | "housenumber" | "street") => PlaceKind::Address,
                    _ => PlaceKind::Place,
                },
                label,
                lon_lat: [x, y],
            })
        })
        .collect())
}

/// A value read as a `T` where it is one, else nothing: an answer's malformed element left out, not the whole answer.
/// Read as it streams, without a tree of the answer built first
struct Lenient<T>(Option<T>);

impl<T> Default for Lenient<T> {
    fn default() -> Self {
        Self(None)
    }
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Lenient<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(LenientVisitor(PhantomData))
    }
}

struct LenientVisitor<T>(PhantomData<T>);

/// A single value as a `T`, nothing when it is not one
fn single<'de, T: Deserialize<'de>>(value: impl IntoDeserializer<'de, value::Error>) -> Lenient<T> {
    Lenient(T::deserialize(value.into_deserializer()).ok())
}

impl<'de, T: Deserialize<'de>> Visitor<'de> for LenientVisitor<T> {
    type Value = Lenient<T>;

    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("any value")
    }

    fn visit_bool<E: de::Error>(self, v: bool) -> Result<Self::Value, E> {
        Ok(single(v))
    }

    fn visit_i64<E: de::Error>(self, v: i64) -> Result<Self::Value, E> {
        Ok(single(v))
    }

    fn visit_u64<E: de::Error>(self, v: u64) -> Result<Self::Value, E> {
        Ok(single(v))
    }

    fn visit_f64<E: de::Error>(self, v: f64) -> Result<Self::Value, E> {
        Ok(single(v))
    }

    fn visit_str<E: de::Error>(self, v: &str) -> Result<Self::Value, E> {
        Ok(single(v.to_owned()))
    }

    fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
        Ok(Lenient(None))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
        // A list where a `T` was expected: read through, left out
        while seq.next_element::<IgnoredAny>()?.is_some() {}

        Ok(Lenient(None))
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
        T::deserialize(value::MapAccessDeserializer::new(map)).map(|t| Lenient(Some(t)))
    }
}

/// An answer of the reverse geocoding: GeoJSON points
#[derive(Deserialize)]
struct Reverse {
    #[serde(default)]
    features: Vec<ReverseFeature>,
}

#[derive(Deserialize)]
struct ReverseFeature {
    geometry: PointGeometry,
    properties: ReverseProperties,
}

#[derive(Deserialize)]
struct PointGeometry {
    coordinates: [f64; 2],
}

/// A place at a position: an address's label, or a point of interest's name with its postcode and town (lists of them
/// in that index, the first taken)
#[derive(Deserialize)]
struct ReverseProperties {
    #[serde(rename = "_type")]
    index: String,
    label: Option<String>,
    toponym: Option<String>,
    #[serde(default)]
    postcode: OneOrMany,
    #[serde(default)]
    city: OneOrMany,
}

/// A text, or a list of them
#[derive(Default, Deserialize)]
#[serde(untagged)]
enum OneOrMany {
    One(String),
    Many(Vec<String>),
    #[default]
    None,
}

impl OneOrMany {
    fn first(&self) -> Option<&str> {
        match self {
            Self::One(text) => Some(text),
            Self::Many(list) => list.first().map(String::as_str),
            Self::None => None,
        }
    }
}

/// The places of a reverse geocoding's answer: addresses by their label, points of interest by their name, postcode
/// and town (`Mont Blanc, 74400 Chamonix-Mont-Blanc`)
///
/// # Errors
///
/// Not JSON, or not GeoJSON points
pub fn read_reverse(json: &[u8]) -> Result<Vec<GeocodedPlace>, String> {
    let answer: Reverse = serde_json::from_slice(json).map_err(|e| e.to_string())?;

    Ok(answer
        .features
        .into_iter()
        .filter_map(|f| {
            let p = f.properties;
            let address = p.index == "address";
            let label = if address {
                p.label?
            } else {
                let name = p.toponym?;
                let town = [p.postcode.first(), p.city.first()]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>();

                if town.is_empty() {
                    name
                } else {
                    format!("{name}, {}", town.join(" "))
                }
            };

            Some(GeocodedPlace {
                label,
                lon_lat: f.geometry.coordinates,
                kind: if address { PlaceKind::Address } else { PlaceKind::Place },
            })
        })
        .collect())
}

/// An answer of a route, what is read of it
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RouteAnswer {
    geometry: LineGeometry,
    distance: f64,
    duration: f64,
    #[serde(default)]
    distance_unit: Option<String>,
    #[serde(default)]
    time_unit: Option<String>,
    bbox: Option<[f64; 4]>,
}

#[derive(Deserialize)]
struct LineGeometry {
    coordinates: Vec<[f64; 2]>,
}

/// The route of an answer, its length in metres and its time in seconds whatever units the answer gave them in
///
/// # Errors
///
/// Not JSON, not a route, or a unit isard does not know
pub fn read_route(json: &[u8]) -> Result<Route, String> {
    let answer: RouteAnswer = serde_json::from_slice(json).map_err(|e| e.to_string())?;
    let metres = match answer.distance_unit.as_deref() {
        None | Some("meter") => 1.0,
        Some("kilometer") => 1000.0,
        Some(unit) => return Err(format!("a distance in {unit}")),
    };
    let seconds = match answer.time_unit.as_deref() {
        None | Some("second") => 1.0,
        Some("minute") => 60.0,
        Some("hour") => 3600.0,
        Some(unit) => return Err(format!("a time in {unit}")),
    };
    let path = answer.geometry.coordinates;
    let bounds = answer.bbox.unwrap_or_else(|| bounds_of(&path));

    Ok(Route {
        path,
        distance: answer.distance * metres,
        duration: answer.duration * seconds,
        bounds,
    })
}

/// The box of a line: west, south, east, north
fn bounds_of(path: &[[f64; 2]]) -> [f64; 4] {
    path.iter().fold(
        [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY],
        |[w, s, e, n], &[x, y]| [w.min(x), s.min(y), e.max(x), n.max(y)],
    )
}

/// An answer of an isochrone: a polygon or several
#[derive(Deserialize)]
struct IsochroneAnswer {
    geometry: AreaGeometry,
}

#[derive(Deserialize)]
#[serde(tag = "type")]
enum AreaGeometry {
    Polygon { coordinates: Vec<Vec<[f64; 2]>> },
    MultiPolygon { coordinates: Vec<Vec<Vec<[f64; 2]>>> },
}

/// The area of an isochrone's answer, as polygons
///
/// # Errors
///
/// Not JSON, or not a polygon
pub fn read_isochrone(json: &[u8]) -> Result<Isochrone, String> {
    let answer: IsochroneAnswer = serde_json::from_slice(json).map_err(|e| e.to_string())?;
    let polygons = match answer.geometry {
        AreaGeometry::Polygon { coordinates } => vec![coordinates],
        AreaGeometry::MultiPolygon { coordinates } => coordinates,
    };

    Ok(Isochrone { polygons })
}

/// An answer of altitudes
#[derive(Deserialize)]
struct ElevationAnswer {
    elevations: Vec<f64>,
}

/// The altitudes of the answer to the URL `asked` (`elevation_urls`), one per point of it, NaN where the service has
/// none
///
/// # Errors
///
/// Not JSON, not a list of altitudes, or not one per point: those of the next requests would go to other points
pub fn read_elevations(json: &[u8], asked: &str) -> Result<Vec<f64>, String> {
    let answer: ElevationAnswer = serde_json::from_slice(json).map_err(|e| e.to_string())?;
    let points = asked
        .split_once("&lat=")
        .map_or(0, |(_, latitudes)| latitudes.split("%7C").count());

    if answer.elevations.len() != points {
        return Err(format!("{} altitudes for {points} points", answer.elevations.len()));
    }

    Ok(answer
        .elevations
        .into_iter()
        .map(|z| if z == NO_ELEVATION { f64::NAN } else { z })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_malformed_results_of_a_completion_left_out() {
        let json =
            br#"{"results":[{"fulltext":"10 Rue de Rivoli, 75004 Paris","x":2.357,"y":48.855,"kind":"housenumber"},
            {"fulltext":"Strasbourg","x":7.75,"y":48.58,"kind":"municipality"},{"fulltext":"no position"},"not a place",
            {"fulltext":"x as text","x":"2","y":1},[1]]}"#;

        assert_eq!(
            read_completion(json).unwrap(),
            [
                GeocodedPlace {
                    label: "10 Rue de Rivoli, 75004 Paris".into(),
                    lon_lat: [2.357, 48.855],
                    kind: PlaceKind::Address
                },
                GeocodedPlace {
                    label: "Strasbourg".into(),
                    lon_lat: [7.75, 48.58],
                    kind: PlaceKind::Place
                },
            ]
        );
        assert!(read_completion(b"<html>").is_err());
    }

    #[test]
    fn no_completion_under_three_characters() {
        assert_eq!(completion_url(" ab ", 5), None);
        assert!(completion_url("abc", 5).is_some());
    }

    #[test]
    fn a_route_in_kilometres_and_minutes_in_metres_and_seconds() {
        let json = br#"{"geometry":{"coordinates":[[1,2],[3,1]]},"distance":2.5,"duration":3,"distanceUnit":"kilometer","timeUnit":"minute"}"#;
        let route = read_route(json).unwrap();

        assert_eq!((route.distance, route.duration), (2500.0, 180.0));
        assert_eq!(route.bounds, [1.0, 1.0, 3.0, 2.0]);
    }

    #[test]
    fn no_altitude_as_nan_and_150_points_a_request() {
        let answer = br#"{"elevations":[12.5,-99999]}"#;
        let heights = read_elevations(answer, &elevation_urls(&[0.0; 2 * 2])[0]).unwrap();

        assert_eq!(heights[0], 12.5);
        assert!(heights[1].is_nan());
        assert_eq!(elevation_urls(&[0.0; 2 * 301]).len(), 3);
        assert_eq!(
            read_elevations(answer, &elevation_urls(&[0.0; 2 * 3])[0]).unwrap_err(),
            "2 altitudes for 3 points"
        );
    }

    #[test]
    fn numbers_written_as_javascript_writes_them() {
        assert_eq!(
            reverse_url([-3.5, 47.0], 3),
            format!("{GEOPLATEFORME}/geocodage/reverse?lon=-3.5&lat=47&index=address,poi&limit=3")
        );
        assert!(
            elevation_urls(&[6.8652, 45.8326, 2.3522, 48.8566])[0]
                .ends_with("&lon=6.8652%7C2.3522&lat=45.8326%7C48.8566")
        );
    }
}
