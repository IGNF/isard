//! The rules a vector layer draws its style layers by (`isard_data::style::layer::LayerRule`), read from the style
//! layers it draws, and which of its lines glow at night: the streets by default (`is_street`), or those the
//! application chooses (the `streets` option of `vectors()`).

use crate::maplibre_style::json::Json;
use crate::maplibre_style::rule::rule;
use isard_data::style::layer::LayerRule;

/// Words of a style layer's id that name a road (`OpenMapTiles`' styles, PLAN IGN's)
const ROADS: [&str; 10] = [
    "road",
    "highway",
    "street",
    "motorway",
    "trunk",
    "primary",
    "secondary",
    "tertiary",
    "minor",
    "routier",
];

/// Words of a style layer's id that name what is not a street, even along a road: its casing, a railway, a path, a
/// tunnel, a label
const NOT_STREETS: [&str; 11] = [
    "casing", "outline", "rail", "path", "track", "ferry", "tunnel", "pier", "area", "pattern", "label",
];

/// Whether the style layer of id `id` draws streets, which glow at night: its id names a road, not its casing, a
/// railway, a path or a tunnel (whatever the case)
#[must_use]
pub fn is_street(id: &str) -> bool {
    let id = id.to_ascii_lowercase();

    ROADS.iter().any(|word| id.contains(word)) && !NOT_STREETS.iter().any(|word| id.contains(word))
}

/// The rules of the style layers `layers` (a style's `layers` array as JSON text, each drawn as vectors), in order;
/// layer `i`'s lines glow at night when `lit[i]` is not 0, or, `lit` empty, when the layer draws streets
/// (`is_street`)
///
/// # Errors
///
/// The text is not a JSON array, one of its layers is not drawn as vectors (a symbol, a raster), or `lit` is neither
/// empty nor one number per layer
pub fn rules(layers: &str, lit: &[u8]) -> Result<Vec<LayerRule>, String> {
    let json = Json::parse(layers).map_err(|e| format!("the style layers are not JSON (byte {})", e.at))?;
    let drawn = json.as_array().ok_or("the style layers are not an array")?;

    if !lit.is_empty() && lit.len() != drawn.len() {
        return Err(format!(
            "{} style layers but {} numbers saying which glow",
            drawn.len(),
            lit.len()
        ));
    }

    drawn
        .iter()
        .enumerate()
        .map(|(i, layer)| {
            let id = layer.get("id").and_then(Json::as_str).unwrap_or_default();
            let glows = lit.get(i).map_or_else(|| is_street(id), |&l| l != 0);

            rule(layer, glows).ok_or_else(|| format!("style layer {i} ({id}) is not drawn as vectors"))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_street_is_a_road_that_is_not_its_casing_nor_a_tunnel() {
        assert!(is_street("highway-primary") && is_street("Road_Minor") && is_street("routier_local"));
        assert!(!is_street("highway-primary-casing") && !is_street("tunnel-motorway") && !is_street("water"));
        assert!(!is_street("road_label") && !is_street("railway"));
    }

    #[test]
    fn the_streets_glow_unless_the_application_says_which() {
        let layers = r#"[{"id":"road_minor","type":"line"},{"id":"water","type":"fill"},{"id":"a","type":"line"}]"#;
        let lit = |rules: Vec<LayerRule>| rules.iter().map(|r| r.lit).collect::<Vec<_>>();

        assert_eq!(lit(rules(layers, &[]).unwrap()), [true, false, false]);
        assert_eq!(lit(rules(layers, &[0, 1, 1]).unwrap()), [false, false, true]);
        assert!(rules(layers, &[1]).is_err());
        assert!(rules(r#"[{"id":"s","type":"symbol"}]"#, &[]).is_err());
        assert!(rules("{}", &[]).is_err());
    }
}
