//! The `raster` layers of a style drawn as vectors (a hillshade, an ortho mixed with its vectors): the raster layers
//! of the map that show them under the style's vector layer, each at its opacity at the camera's zoom.

use super::Drawn;
use super::expression::{Compiler, Context, Expression, NoProperties};
use super::json::Json;
use super::value::Value;
use crate::vector_tiles::mvt::GeometryType;

/// A `raster` layer of a style as a raster layer of the map shows it
#[derive(Debug)]
struct RasterLayer {
    source: String,
    /// The zooms it shows over, the last excluded
    zooms: [f64; 2],
    /// Its `raster-opacity`; None: 1
    opacity: Option<Expression>,
}

/// The `raster` layers of a style, in order
#[derive(Debug)]
pub struct StyleRasters {
    layers: Vec<RasterLayer>,
    under: usize,
    unsupported: Vec<String>,
}

impl StyleRasters {
    /// Those of a style's `layers` that are shown and whose source is among `sources`
    #[must_use]
    pub fn of(layers: &[Json], sources: &[String]) -> Self {
        let kind = |layer: &Json| layer.get("type").and_then(Json::as_str).unwrap_or_default().to_owned();
        let mut compiler = Compiler::default();
        let shown: Vec<RasterLayer> = layers
            .iter()
            .filter(|layer| kind(layer) == "raster" && !hidden(layer))
            .filter_map(|layer| {
                let source = layer.get("source")?.as_str()?;
                let zoom = |key: &str, fallback: f64| layer.get(key).and_then(Json::as_f64).unwrap_or(fallback);

                sources.iter().any(|known| known == source).then(|| RasterLayer {
                    source: source.to_owned(),
                    zooms: [zoom("minzoom", 0.0), zoom("maxzoom", 24.0)],
                    opacity: super::compiled(layer.get("paint"), "raster-opacity", &mut compiler),
                })
            })
            .collect();
        let before: Vec<Drawn> = layers
            .iter()
            .take_while(|layer| kind(layer) != "raster")
            .filter_map(|layer| Drawn::of(&kind(layer)))
            .collect();
        let under = if !shown.is_empty() && before.iter().all(|drawn| *drawn == Drawn::Background) {
            before.len()
        } else {
            0
        };

        Self {
            layers: shown,
            under,
            unsupported: compiler.unsupported.into_iter().collect(),
        }
    }

    /// The operators of their opacities isard does not know (they give no value)
    #[must_use]
    pub fn unsupported(&self) -> &[String] {
        &self.unsupported
    }

    /// The source of each
    #[must_use]
    pub fn sources(&self) -> Vec<String> {
        self.layers.iter().map(|layer| layer.source.clone()).collect()
    }

    /// How many of the layers drawn as vectors come before the first of them when they are all backgrounds: the vector
    /// layer draws these under the raster layers (a background, a hillshade over it, then the fills and lines). A fill
    /// or a line before a raster layer in the style stays over it: 0
    #[must_use]
    pub fn under(&self) -> usize {
        self.under
    }

    /// The opacity of each at a zoom, 0 to 1: 0 out of its zooms
    #[must_use]
    pub fn opacities(&self, zoom: f64) -> Vec<f64> {
        let context = Context {
            zoom,
            geometry_type: GeometryType::Unknown,
            id: None,
            properties: &NoProperties,
        };

        self.layers
            .iter()
            .map(|layer| {
                let [from, to] = layer.zooms;

                if zoom < from || zoom >= to {
                    return 0.0;
                }

                match layer.opacity.as_ref().map(|opacity| opacity.evaluate(&context)) {
                    Some(Value::Number(opacity)) if !opacity.is_nan() => opacity.clamp(0.0, 1.0),
                    _ => 1.0,
                }
            })
            .collect()
    }
}

/// Whether a style layer is hidden (`visibility`)
fn hidden(layer: &Json) -> bool {
    layer
        .get("layout")
        .and_then(|layout| layout.get("visibility"))
        .and_then(Json::as_str)
        == Some("none")
}

#[cfg(test)]
mod tests {
    use super::*;

    const BACKGROUND: &str = r#"{"id": "background", "type": "background"}"#;
    const WATER: &str = r#"{"id": "water", "type": "fill", "source-layer": "water"}"#;
    const RELIEF: &str = r#"{"id": "relief", "type": "raster", "source": "shade", "maxzoom": 7,
        "paint": {"raster-opacity": ["interpolate", ["linear"], ["zoom"], 0, 0.6, 6, 0.1]}}"#;

    fn rasters(layers: &[&str], sources: &[&str]) -> StyleRasters {
        let layers: Vec<Json> = layers.iter().map(|l| Json::parse(l).expect("JSON")).collect();
        let sources: Vec<String> = sources.iter().map(|s| (*s).to_owned()).collect();

        StyleRasters::of(&layers, &sources)
    }

    #[test]
    fn a_raster_layer_has_its_source_its_opacity_at_a_zoom_and_none_out_of_its_zooms() {
        let rasters = rasters(&[BACKGROUND, RELIEF, WATER], &["shade"]);

        assert_eq!(rasters.sources(), ["shade"]);
        assert!((rasters.opacities(0.0)[0] - 0.6).abs() < 1e-12);
        assert!((rasters.opacities(3.0)[0] - 0.35).abs() < 1e-12);
        assert_eq!(rasters.opacities(7.0), [0.0]);
        // The background before it is drawn under it
        assert_eq!(rasters.under(), 1);
    }

    #[test]
    fn a_fill_before_the_raster_layer_stays_over_it() {
        assert_eq!(rasters(&[BACKGROUND, WATER, RELIEF], &["shade"]).under(), 0);
    }

    #[test]
    fn a_hidden_raster_layer_or_one_of_an_unknown_source_is_left_out() {
        let hidden = r#"{"type": "raster", "source": "shade", "layout": {"visibility": "none"}}"#;

        for (layers, sources) in [
            ([BACKGROUND, hidden], ["shade"]),
            ([BACKGROUND, RELIEF], ["other"]),
            ([BACKGROUND, WATER], ["shade"]),
        ] {
            let rasters = rasters(&layers, &sources);

            assert_eq!(rasters.sources(), [] as [String; 0]);
            assert_eq!(rasters.under(), 0);
        }
    }

    #[test]
    fn an_opacity_isard_cannot_evaluate_is_1_and_its_operator_named() {
        let relief = r#"{"type": "raster", "source": "shade", "paint": {"raster-opacity": ["distance", {}]}}"#;
        let rasters = rasters(&[relief], &["shade"]);

        assert_eq!(rasters.opacities(0.0), [1.0]);
        assert_eq!(rasters.unsupported(), ["distance"]);
    }
}
