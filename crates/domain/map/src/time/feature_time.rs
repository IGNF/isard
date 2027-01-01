//! The features shown by the dates in their properties: when each one stands

use serde::Deserialize;

/// When a feature stands, by its properties (`time` of the feature layers, the extrusions and 3D Tiles): from the date
/// in `start` on, until the one in `end` (excluded); shown at the map's time only (`setTime`, `play`). A date is a year
/// (up to 9999), milliseconds since 1970 or a date in text (`'1889-03-31'`); a feature without one stands from always,
/// or for ever
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[cfg_attr(isard_api, api(interface))]
pub struct FeatureTime {
    /// The property of the date it stands from: a building's construction
    pub start: Option<String>,
    /// The property of the date it stands until: its demolition
    pub end: Option<String>,
}

impl FeatureTime {
    /// The properties of the two dates, `start` and `end`
    #[must_use]
    pub fn properties(&self) -> [Option<&str>; 2] {
        [self.start.as_deref(), self.end.as_deref()]
    }
}

/// When a feature stands (ms) by its two dates (`dates::of_property`, in the properties `FeatureTime::properties`
/// names): from the first (always without one) until the second (excluded; for ever without one)
#[must_use]
pub fn span([start, end]: [Option<f64>; 2]) -> [f64; 2] {
    [start.unwrap_or(f64::NEG_INFINITY), end.unwrap_or(f64::INFINITY)]
}

/// Whether a feature standing from a date until another (`span`) stands at `now` (ms)
#[must_use]
pub fn stands_at([from, until]: [f64; 2], now: f64) -> bool {
    from <= now && now < until
}
