//! How a 3D Tiles layer's tiles are refined and drawn, as the page and the application give it (`Tiles3dStyle`, read
//! from the page's object as JSON), and the numbers the graphic engine draws from it (`Tiles3dStyle::drawn`)

use crate::maplibre_style::color::css_color;
use crate::style_json;
use isard_graphic_engine::renderer::tiles3d::TileStyle;
use isard_map::time::feature_time::FeatureTime;
use serde::{Deserialize, Deserializer};

/// The largest size of the points (CSS pixels)
const MAX_POINT_SIZE: f64 = 64.0;

/// How a 3D Tiles layer's tiles are refined and drawn: `addTiles3d`'s options, `setStyle`'s (some of it, the rest
/// kept). Read by the engine from the page's object (`from_json`), given as it is by an application
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
#[cfg_attr(isard_api, api(interface))]
pub struct Tiles3dStyle {
    /// Screen-space error (CSS pixels) above which a tile is refined: 16 by default, lower is finer and heavier
    #[serde(deserialize_with = "error")]
    #[cfg_attr(isard_api, api(default = "16"))]
    pub max_screen_space_error: f64,
    /// Opacity of the layer, 0 to 1 (default 1)
    #[serde(deserialize_with = "opacity")]
    #[cfg_attr(isard_api, api(default = "1"))]
    pub opacity: f64,
    /// Size of the points of point cloud tiles (`.pnts`, glTF points), CSS pixels: 2 by default
    #[cfg_attr(isard_api, api(ts = "number | undefined"))]
    pub point_size: Option<f64>,
    /// A CSS color multiplying the textures of the meshes, the color of the untextured ones (buildings without
    /// textures are light grey without it); none by default
    #[cfg_attr(isard_api, api(ts = "string | undefined"))]
    pub color: Option<String>,
    /// Each feature's color from its properties (a building's height, its use: a thematic map), in place of `color`: a
    /// CSS color, or undefined for the layer's. Asked once for each feature of a tile, when the tile is first drawn, and
    /// again for every tile when it changes: keep the same function from one change of the style to the next
    // A function of the page, which its JSON leaves out: given apart (`Tiles3dLayer::set_feature_colors`)
    #[cfg(isard_api)]
    #[api(ts = "FeatureColor | undefined")]
    pub feature_color: Option<Page>,
    /// Its features shown at the map's time only, by the dates of their properties (default all, whatever the time):
    /// the buildings of a city as it grew
    #[cfg_attr(isard_api, api(ts = "FeatureTime | undefined"))]
    pub time: Option<FeatureTime>,
}

/// The error of the page's JSON, which writes null for an infinite one: never reached, no tile is refined
fn error<'de, D: Deserializer<'de>>(json: D) -> Result<f64, D::Error> {
    Option::deserialize(json).map(|error| error.unwrap_or(f64::INFINITY))
}

/// The opacity of the page's JSON, its default for null (given so, or not a finite number)
fn opacity<'de, D: Deserializer<'de>>(json: D) -> Result<f64, D::Error> {
    Option::deserialize(json).map(|opacity| opacity.unwrap_or(Tiles3dStyle::default().opacity))
}

impl Default for Tiles3dStyle {
    fn default() -> Self {
        Self {
            max_screen_space_error: 16.0,
            opacity: 1.0,
            point_size: None,
            color: None,
            time: None,
        }
    }
}

impl Tiles3dStyle {
    /// The style of the page's object as JSON (its fields left out at their defaults)
    ///
    /// # Errors
    ///
    /// The JSON is not a 3D Tiles layer's style (an option of another type, which the error names)
    pub fn from_json(json: &str) -> Result<Self, String> {
        style_json::read(json).map_err(|e| format!("a 3D Tiles layer's style: {e}"))
    }

    /// This style with its error times `error_scale`: coarser tiles at a lower quality of the map
    #[must_use]
    pub fn coarser_by(mut self, error_scale: f64) -> Self {
        self.max_screen_space_error *= error_scale;

        self
    }

    /// The numbers its tiles are drawn by: a size out of its range at its default, an empty color as none
    ///
    /// # Errors
    ///
    /// Its color is not a CSS color
    pub fn drawn(&self) -> Result<TileStyle, String> {
        let color = self
            .color
            .as_deref()
            .filter(|css| !css.is_empty())
            .map(|css| css_color("color", css))
            .transpose()?;

        Ok(TileStyle {
            color: color.map(|color| {
                let [r, g, b, _] = color.0;

                [r, g, b].map(|c| c.clamp(0.0, 1.0) as f32)
            }),
            opacity: self.opacity as f32,
            point_size: self
                .point_size
                .filter(|size| size.is_finite() && *size > 0.0)
                .unwrap_or(TileStyle::default().point_size)
                .min(MAX_POINT_SIZE),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_from_the_page_what_it_leaves_out_at_its_default() {
        let style = Tiles3dStyle::from_json(
            r##"{"maxScreenSpaceError":8,"opacity":0.5,"pointSize":3,"color":"#ff0000","time":{"start":"built"}}"##,
        )
        .unwrap();

        assert!((style.max_screen_space_error - 8.0).abs() < f64::EPSILON);
        assert_eq!(
            style.time,
            Some(FeatureTime {
                start: Some("built".to_owned()),
                end: None
            })
        );
        assert_eq!(
            style.drawn().unwrap(),
            TileStyle {
                color: Some([1.0, 0.0, 0.0]),
                opacity: 0.5,
                point_size: 3.0
            }
        );
        assert_eq!(Tiles3dStyle::from_json("{}").unwrap(), Tiles3dStyle::default());
    }

    #[test]
    fn a_lower_quality_multiplies_the_error_given_or_by_default_and_nothing_else() {
        for (json, error) in [
            ("{}", 32.0),
            (r#"{"maxScreenSpaceError":4}"#, 8.0),
            (r#"{"maxScreenSpaceError":0}"#, 0.0),
        ] {
            let style = Tiles3dStyle::from_json(json).unwrap();

            assert_eq!(
                style.clone().coarser_by(2.0),
                Tiles3dStyle {
                    max_screen_space_error: error,
                    ..style
                }
            );
        }
    }

    #[test]
    fn the_page_s_defaults_are_these() {
        // What the page fills in where an option is left out (`addTiles3d`), written beside each field
        let declared = include_str!("style.rs");
        let defaults = Tiles3dStyle::default();

        for (field, default) in [
            ("max_screen_space_error", defaults.max_screen_space_error),
            ("opacity", defaults.opacity),
        ] {
            let written = format!("default = \"{default}\"))]\n    pub {field}: ");

            assert!(declared.contains(&written), "{written}");
        }
    }

    #[test]
    fn an_infinite_error_which_json_writes_null_refines_no_tile() {
        let style = Tiles3dStyle::from_json(r#"{"maxScreenSpaceError":null}"#).unwrap();

        assert!(style.max_screen_space_error.is_infinite());
    }

    #[test]
    fn an_opacity_that_is_no_number_is_the_default() {
        let style = Tiles3dStyle::from_json(r#"{"opacity":null}"#).unwrap();

        assert_eq!(style, Tiles3dStyle::default());
    }

    #[test]
    fn an_option_of_another_type_is_refused_by_its_name() {
        assert_eq!(
            Tiles3dStyle::from_json(r#"{"maxScreenSpaceError":8,"opacity":"0.5"}"#).unwrap_err(),
            "a 3D Tiles layer's style: opacity: invalid type: string \"0.5\", expected f64"
        );
    }

    #[test]
    fn a_size_out_of_its_range_is_the_default_or_the_largest() {
        let size = |point_size| {
            let style = Tiles3dStyle {
                point_size,
                ..Tiles3dStyle::default()
            };

            style.drawn().unwrap().point_size
        };

        assert_eq!(
            [None, Some(-2.0), Some(f64::NAN), Some(100.0)].map(size),
            [2.0, 2.0, 2.0, 64.0]
        );
    }

    #[test]
    fn a_color_that_is_not_one_is_refused_an_empty_one_is_none() {
        let drawn = |css: &str| {
            let style = Tiles3dStyle {
                color: Some(css.to_owned()),
                ..Tiles3dStyle::default()
            };

            style.drawn()
        };

        assert_eq!(drawn("redd").unwrap_err(), "color: \"redd\" is not a CSS color");
        assert_eq!(drawn("").unwrap().color, None);
    }
}
