//! The vector styles isard knows by name, read from their data file (`data/vector-styles.json`, the one place they
//! are written, credits included: the SDK's constants `OPENFREEMAP_STYLES`, `PLAN_STYLES`, `VECTOR_BASEMAPS` and
//! `styleAttribution` are generated from it too).

use crate::maplibre_style::json::Json;

/// The data file, built into the crate
const KNOWN_STYLES: &str = include_str!("../../data/vector-styles.json");

/// The data file read (it is part of the crate: a malformed one fails its tests)
fn known() -> Json {
    Json::parse(KNOWN_STYLES).expect("data/vector-styles.json is JSON")
}

/// The style of a vector basemap by name (`"osm-liberty"`, `"ign-plan-vector"`): its URL, none for an unknown name
pub fn basemap_style(name: &str) -> Option<String> {
    let known = known();
    let pair = known.get("basemaps")?.get(name)?.as_array()?;
    let (group, style) = (pair.first()?.as_str()?, pair.get(1)?.as_str()?);

    known
        .get("styles")?
        .get(group)?
        .get("urls")?
        .get(style)?
        .as_str()
        .map(str::to_owned)
}

/// Credits written in the data file by name (`"IGN_ATTRIBUTION"`): their HTML, none for an unknown name. The relief's
/// models are credited from it too
pub fn credits(name: &str) -> Option<String> {
    known()
        .get("credits")?
        .get(name)?
        .get("html")?
        .as_str()
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_basemap_names_its_style() {
        assert_eq!(
            basemap_style("osm-liberty").as_deref(),
            Some("https://tiles.openfreemap.org/styles/liberty")
        );
        assert!(basemap_style("ign-plan-grey-vector").is_some_and(|url| url.ends_with("PLAN.IGN/gris.json")));
        assert_eq!(basemap_style("nowhere"), None);
    }
}
