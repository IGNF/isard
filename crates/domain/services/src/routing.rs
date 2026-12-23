//! Routing: the route between two places (`Router::route`), and the area reached from a place within a time or a
//! distance (`Router::isochrone`). The Géoplateforme's is the default (`geoplateforme::Geoplateforme`).

use crate::ServiceError;
use serde::Serialize;

/// A choice written by its name, the same in the SDK (`profile: 'pedestrian'`) and in the Géoplateforme's requests
pub trait Named: Copy + PartialEq + 'static {
    /// Each value and its name
    const NAMES: &'static [(Self, &'static str)];

    /// Its name
    #[must_use]
    fn name(self) -> &'static str {
        Self::NAMES
            .iter()
            .find(|(value, _)| *value == self)
            .map_or("", |(_, name)| name)
    }

    /// The value of a name, none for another
    #[must_use]
    fn from_name(name: &str) -> Option<Self> {
        Self::NAMES.iter().find(|(_, n)| *n == name).map(|(value, _)| *value)
    }
}

impl Named for TravelProfile {
    const NAMES: &'static [(Self, &'static str)] = &[(Self::Car, "car"), (Self::Pedestrian, "pedestrian")];
}

impl Named for RouteOptimization {
    const NAMES: &'static [(Self, &'static str)] = &[(Self::Fastest, "fastest"), (Self::Shortest, "shortest")];
}

impl Named for IsochroneCost {
    const NAMES: &'static [(Self, &'static str)] = &[(Self::Time, "time"), (Self::Distance, "distance")];
}

impl Named for IsochroneDirection {
    const NAMES: &'static [(Self, &'static str)] = &[(Self::Departure, "departure"), (Self::Arrival, "arrival")];
}

/// How one travels
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(isard_api, api(union, rename_all = "lowercase", module = "services"))]
pub enum TravelProfile {
    /// By car
    #[default]
    Car,
    /// On foot
    Pedestrian,
}

/// What a route makes the least of
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(isard_api, api(union, rename_all = "lowercase", module = "services"))]
pub enum RouteOptimization {
    /// The time
    #[default]
    Fastest,
    /// The distance
    Shortest,
}

/// What bounds an isochrone
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(isard_api, api(union, rename_all = "lowercase", module = "services"))]
pub enum IsochroneCost {
    /// A time, seconds
    #[default]
    Time,
    /// A distance, metres
    Distance,
}

/// Whether an isochrone is the area reached from its place or the area that reaches it
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(isard_api, api(union, rename_all = "lowercase", module = "services"))]
pub enum IsochroneDirection {
    /// Reached from the place
    #[default]
    Departure,
    /// From where the place is reached
    Arrival,
}

/// A route asked for: from `start` to `end` (longitudes and latitudes, degrees)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RouteQuery {
    /// Where it starts
    pub start: [f64; 2],
    /// Where it ends
    pub end: [f64; 2],
    /// How one travels
    pub profile: TravelProfile,
    /// What it makes the least of
    pub optimization: RouteOptimization,
}

/// A route found
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(isard_api, api(record, entry = "geoplateforme", module = "services"))]
pub struct Route {
    /// Its line, longitudes and latitudes (degrees), from its start to its end
    #[cfg_attr(isard_api, api(ts = "[lon: number, lat: number][]"))]
    pub path: Vec<[f64; 2]>,
    /// Its length, metres
    pub distance: f64,
    /// Its time, seconds
    pub duration: f64,
    /// The box of its line: west, south, east, north (degrees)
    #[cfg_attr(isard_api, api(ts = "[west: number, south: number, east: number, north: number]"))]
    pub bounds: [f64; 4],
}

/// An isochrone asked for: the area reached from `point` (or that reaches it) within `value` of `cost`
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IsochroneQuery {
    /// Its place: longitude and latitude, degrees
    pub point: [f64; 2],
    /// How one travels
    pub profile: TravelProfile,
    /// What bounds it
    pub cost: IsochroneCost,
    /// How much of it: seconds for a time, metres for a distance
    pub value: f64,
    /// Reached from the place, or reaching it
    pub direction: IsochroneDirection,
}

/// The area an isochrone found
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(isard_api, api(record, entry = "geoplateforme", module = "services"))]
pub struct Isochrone {
    /// Its polygons, each its outer ring then its holes, longitudes and latitudes (degrees)
    #[cfg_attr(isard_api, api(ts = "[lon: number, lat: number][][][]"))]
    pub polygons: Vec<Vec<Vec<[f64; 2]>>>,
}

/// Routes and isochrones
pub trait Router {
    /// The route of `query`; None when there is none (no road between them)
    ///
    /// # Errors
    ///
    /// The service failed or its answer is unreadable
    fn route(&self, query: &RouteQuery) -> impl Future<Output = Result<Option<Route>, ServiceError>>;

    /// The area of `query`; None when there is none (the place far from any road)
    ///
    /// # Errors
    ///
    /// The service failed or its answer is unreadable
    fn isochrone(&self, query: &IsochroneQuery) -> impl Future<Output = Result<Option<Isochrone>, ServiceError>>;
}
