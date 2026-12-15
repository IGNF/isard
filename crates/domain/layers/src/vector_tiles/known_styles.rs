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

/// Every style of the data file by name (`"liberty"`, `"standard"`…) and its URL, group after group as the file
/// writes them: the styles `isard assets` gathers for a closed network
#[must_use]
pub fn style_urls() -> Vec<(String, String)> {
    let known = known();
    let Some(Json::Object(groups)) = known.get("styles") else {
        return Vec::new();
    };

    groups
        .iter()
        .filter_map(|(_, group)| match group.get("urls") {
            Some(Json::Object(urls)) => Some(urls),
            _ => None,
        })
        .flatten()
        .filter_map(|(name, url)| Some((name.clone(), url.as_str()?.to_owned())))
        .collect()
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

    #[test]
    fn every_style_is_named_with_its_url() {
        let styles = style_urls();

        assert!(styles.contains(&("liberty".into(), "https://tiles.openfreemap.org/styles/liberty".into())));
        assert!(
            styles
                .iter()
                .any(|(name, url)| name == "standard" && url.ends_with("PLAN.IGN/standard.json"))
        );
    }
}
