//! The map's basemaps by name, whatever their tiles (the Géoplateforme's rasters, `geoplateforme::basemap`; the vector
//! styles, `vector_tiles::known_styles`): the sea's color under each and the names they had before. The SDK's
//! `setBasemap` and the native app read them.

/// The color of the globe under a basemap's tiles (the sea, seen past them: the polar caps), RGB 0-1; none for a name
/// that is not a basemap's
#[must_use]
pub fn sea(name: &str) -> Option<[f64; 3]> {
    match name {
        "osm-positron" => Some([0.761, 0.784, 0.792]),
        "osm-liberty" => Some([0.62, 0.741, 1.0]),
        "osm-bright" => Some([0.682, 0.812, 0.886]),
        "osm-dark" => Some([0.106, 0.106, 0.114]),
        "ign-plan" | "ign-plan-vector" => Some([0.667, 0.835, 0.914]),
        "ign-plan-grey" | "ign-plan-grey-vector" => Some([0.792, 0.792, 0.792]),
        "ign-ortho" => Some([0.039, 0.231, 0.349]),
        "none" => Some([0.85, 0.85, 0.83]),
        _ => None,
    }
}

/// The name now of a Géoplateforme basemap named as before isard 0.5 (`plan` is `ign-plan`); none for another name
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_basemap_has_its_sea_and_the_former_names_their_new_one() {
        assert_eq!(sea("ign-ortho"), Some([0.039, 0.231, 0.349]));
        assert_eq!(sea("ign-plan-vector"), sea("ign-plan"));
        assert_eq!(sea("ortho"), None);
        assert_eq!(renamed("plan-grey"), Some("ign-plan-grey"));
        assert_eq!(renamed("ign-plan"), None);
    }
}
