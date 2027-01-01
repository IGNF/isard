//! The map's basemaps by name, whatever their tiles (the Géoplateforme's rasters, `geoplateforme::basemap`; the vector
//! styles, `maplibre_style::known_styles`): the sea's color under each and the names isard 0.5 replaced. The SDK's
//! `setBasemap` and the native app read them.

use super::geoplateforme;

/// The color of the globe under a basemap's tiles (the sea, seen past them: the polar caps), RGB 0-1; none for a name
/// that is not a basemap's. A raster basemap's is in its preset (`geoplateforme::Basemap::sea`); a vector one's here,
/// the data file's JSON being too heavy for the map's module (a test checks every vector basemap has one)
#[must_use]
pub fn sea(name: &str) -> Option<[f64; 3]> {
    match name {
        "osm-positron" => Some([0.761, 0.784, 0.792]),
        "osm-liberty" => Some([0.62, 0.741, 1.0]),
        "osm-bright" => Some([0.682, 0.812, 0.886]),
        "osm-dark" => Some([0.106, 0.106, 0.114]),
        "ign-plan-vector" => geoplateforme::basemap("ign-plan").and_then(|basemap| basemap.sea),
        "ign-plan-grey-vector" => geoplateforme::basemap("ign-plan-grey").and_then(|basemap| basemap.sea),
        "none" => Some([0.85, 0.85, 0.83]),
        _ => geoplateforme::basemap(name).and_then(|basemap| basemap.sea),
    }
}

/// The name now of a Géoplateforme basemap by the name isard 0.5 replaced (`plan` is `ign-plan`); none for another name
#[must_use]
pub fn renamed(name: &str) -> Option<&'static str> {
    match name {
        "plan" => Some("ign-plan"),
        "plan-grey" => Some("ign-plan-grey"),
        "ortho" => Some("ign-ortho"),
        "plan-vector" => Some("ign-plan-vector"),
        "plan-grey-vector" => Some("ign-plan-grey-vector"),
        _ => None,
    }
}

/// Whether `name` is a basemap's
///
/// # Errors
///
/// A name isard 0.5 replaced, with the one it has now; a name no basemap has
pub fn check(name: &str) -> Result<(), String> {
    if let Some(now) = renamed(name) {
        return Err(format!("the basemap '{name}' is now named '{now}'"));
    }
    if sea(name).is_none() {
        return Err(format!("unknown basemap '{name}'"));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_basemap_has_its_sea_and_the_former_names_their_new_one() {
        assert_eq!(sea("ign-ortho"), Some([0.039, 0.231, 0.349]));
        assert_eq!(sea("ign-plan-vector"), sea("ign-plan"));
        assert_eq!(sea("osm-dark"), Some([0.106, 0.106, 0.114]));
        assert_eq!(sea("ortho"), None);
        assert_eq!(renamed("plan-grey"), Some("ign-plan-grey"));
        assert_eq!(renamed("ign-plan"), None);
    }

    #[test]
    fn a_name_no_basemap_has_is_refused_a_former_one_with_the_new() {
        assert_eq!(check("none"), Ok(()));
        assert_eq!(check("ign-ortho"), Ok(()));
        assert_eq!(
            check("ortho").unwrap_err(),
            "the basemap 'ortho' is now named 'ign-ortho'"
        );
        assert_eq!(check("nope").unwrap_err(), "unknown basemap 'nope'");
        // The relief's shading, no basemap
        assert_eq!(check("hillshade").unwrap_err(), "unknown basemap 'hillshade'");
    }

    #[test]
    fn every_vector_basemap_of_the_data_file_has_its_sea() {
        use crate::maplibre_style::json::Json;

        let known = Json::parse(include_str!("../../data/vector-styles.json")).unwrap();
        let Some(Json::Object(basemaps)) = known.get("basemaps") else {
            panic!("the data file lists its basemaps");
        };

        assert!(basemaps.iter().all(|(name, _)| sea(name).is_some()));
    }
}
