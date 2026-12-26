//! The features shown by the dates in their properties: when each one stands

/// When a feature stands, by its properties (`time` of the feature layers, the extrusions and 3D Tiles): from the date
/// in `start` on, until the one in `end` (excluded); shown at the map's time only (`setTime`, `play`). A date is a year
/// (up to 9999), milliseconds since 1970 or a date in text (`'1889-03-31'`); a feature without one stands from always,
/// or for ever
#[derive(Debug, Default, PartialEq, Eq)]
#[cfg_attr(isard_api, api(interface))]
pub struct FeatureTime {
    /// The property of the date it stands from: a building's construction
    pub start: Option<String>,
    /// The property of the date it stands until: its demolition
    pub end: Option<String>,
}

impl FeatureTime {
    /// When a feature stands (ms): from the date of its `start` property (always without one) until that of its `end`
    /// (excluded; for ever without one). `date` reads the date in one of its properties (`dates::of_property`)
    pub fn span(&self, date: impl Fn(&str) -> Option<f64>) -> [f64; 2] {
        let date_in = |property: &Option<String>| date(property.as_deref()?);

        [
            date_in(&self.start).unwrap_or(f64::NEG_INFINITY),
            date_in(&self.end).unwrap_or(f64::INFINITY),
        ]
    }
}

/// Whether a feature standing from a date until another (`FeatureTime::span`) stands at `now` (ms)
#[must_use]
pub fn stands_at([from, until]: [f64; 2], now: f64) -> bool {
    from <= now && now < until
}
