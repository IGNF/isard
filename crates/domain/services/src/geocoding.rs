//! Geocoding: the places matching a text as it is typed (`Geocoder`), the places at a position (`ReverseGeocoder`).
//! The search bar shows the suggestions of any `Geocoder`; the Géoplateforme's is the default
//! (`geoplateforme::Geoplateforme`).

use crate::ServiceError;
use serde::Serialize;

/// A place a geocoder found: its label, its position and its kind
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(isard_api, api(record, entry = "geoplateforme", module = "services"))]
pub struct GeocodedPlace {
    /// The full label (`10 Rue de Rivoli, 75004 Paris`)
    pub label: String,
    /// Its longitude and latitude, degrees
    #[cfg_attr(isard_api, api(ts = "[lon: number, lat: number]"))]
    pub lon_lat: [f64; 2],
    /// A street address, a place name (a town, a monument, a summit), or coordinates typed in the search bar
    pub kind: PlaceKind,
}

/// What a place is
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(isard_api, api(union, rename_all = "lowercase", module = "services"))]
pub enum PlaceKind {
    /// A street address, or a street
    Address,
    /// A place name: a town, a monument, a summit
    Place,
    /// Coordinates typed in the search bar
    Coordinates,
}

/// The places matching a text as it is typed
pub trait Geocoder {
    /// The places matching `text`, the best first, at most `count`
    ///
    /// # Errors
    ///
    /// The service failed or its answer is unreadable
    fn geocode(&self, text: &str, count: u32) -> impl Future<Output = Result<Vec<GeocodedPlace>, ServiceError>>;
}

/// The places at a position
pub trait ReverseGeocoder {
    /// The places at `lon_lat` (degrees), the nearest first, at most `count`
    ///
    /// # Errors
    ///
    /// The service failed or its answer is unreadable
    fn reverse(&self, lon_lat: [f64; 2], count: u32) -> impl Future<Output = Result<Vec<GeocodedPlace>, ServiceError>>;
}
