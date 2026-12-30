//! The backdrop's settings as the page gives them: the body the map is drawn on (`GeoMapOptions.body`) with its halo and
//! the color of its globe, the atmosphere over the plane (`GeoMapOptions.atmosphere`), their defaults filled in.

use super::{Atmosphere, EARTH_COLOR, HALO, NO_HALO};
use crate::maplibre_style::color::parse_css_color;
use isard_geodesy::body::Body;
use serde::Deserialize;

/// The Moon's globe where no tile covers it, a grey of its regolith
const MOON_COLOR: &str = "#77756f";
/// Mars's
const MARS_COLOR: &str = "#b5714a";
/// Mars's halo, a faint butterscotch of dust
const MARS_HALO: &str = "rgba(232, 168, 120, 0.6)";
/// Another body's
const BODY_COLOR: &str = "#808080";

/// The body the map is drawn on and how its globe looks
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CelestialBody {
    /// Its ellipsoid and the range of its relief
    pub body: Body,
    /// The halo of its atmosphere: RGB 0-1 and its strength, 0 without an atmosphere
    pub halo: [f32; 4],
    /// The color of its globe where no tile covers it (RGB 0-1)
    pub color: [f32; 3],
}

/// The page's `CelestialBody`: a name, or a body's options
#[derive(Deserialize)]
#[serde(untagged)]
enum Given {
    Named(Name),
    Other(BodyOptions),
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Name {
    Earth,
    Moon,
    Mars,
}

#[derive(Deserialize)]
struct BodyOptions {
    radius: f64,
    flattening: Option<f64>,
    atmosphere: Option<Air>,
    color: Option<String>,
    relief: Option<(f64, f64)>,
}

/// An atmosphere's halo: the Earth's (`true`), none, or of a CSS color
#[derive(Deserialize)]
#[serde(untagged)]
enum Air {
    Earth(bool),
    Colored(String),
}

impl CelestialBody {
    /// The body the page names or describes (JSON)
    ///
    /// # Errors
    ///
    /// When `json` is neither `"earth"`, `"moon"`, `"mars"` nor a body with its radius, its sizes are not ones, or it
    /// has a color that is not one or a relief that does not hold its datum
    pub fn from_json(json: &str) -> Result<Self, String> {
        let given = serde_json::from_str(json).map_err(|_| {
            format!("body: {json} is none of \"earth\", \"moon\", \"mars\" and a body with its radius in metres ({{ radius, flattening, atmosphere, color, relief }}, the radius alone required)")
        })?;

        Ok(match given {
            Given::Named(Name::Earth) => Self {
                body: Body::EARTH,
                halo: HALO,
                color: EARTH_COLOR,
            },
            Given::Named(Name::Moon) => Self {
                body: Body::MOON,
                halo: NO_HALO,
                color: rgb("body: color", MOON_COLOR)?,
            },
            Given::Named(Name::Mars) => Self {
                body: Body::MARS,
                halo: css_halo(MARS_HALO)?,
                color: rgb("body: color", MARS_COLOR)?,
            },
            Given::Other(options) => {
                let described = options.body()?;
                let Body { radius, flattening, .. } = described.body;

                if !(radius.is_finite() && radius > 0.0 && (0.0..1.0).contains(&flattening)) {
                    return Err(format!(
                        "body: a radius over 0 and a flattening from 0 to 1 expected, {radius} and {flattening} given"
                    ));
                }

                described
            }
        })
    }
}

impl BodyOptions {
    fn body(&self) -> Result<CelestialBody, String> {
        // The caller refuses a radius that is not positive: 0 here, so that the error names it and not the relief
        let radius = self.radius.max(0.0);
        let relief = self.relief.unwrap_or((-0.01 * radius, 0.01 * radius));
        let (lowest, highest) = relief;

        if !(lowest <= 0.0 && highest >= 0.0) {
            return Err(format!(
                "body: relief: [{lowest}, {highest}] is not a lowest and a highest height, metres, with 0 between them"
            ));
        }

        Ok(CelestialBody {
            body: Body {
                radius: self.radius,
                flattening: self.flattening.unwrap_or(0.0),
                relief,
            },
            halo: match &self.atmosphere {
                Some(Air::Earth(true)) => HALO,
                Some(Air::Colored(color)) => css_halo(color)?,
                Some(Air::Earth(false)) | None => NO_HALO,
            },
            color: rgb("body: color", self.color.as_deref().unwrap_or(BODY_COLOR))?,
        })
    }
}

/// The page's `AtmosphereOptions`
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AtmosphereOptions {
    sky_color: Option<String>,
    horizon_color: Option<String>,
    fog_color: Option<String>,
    sky_horizon_blend: Option<f32>,
    horizon_fog_blend: Option<f32>,
    fog_ground_blend: Option<f32>,
}

impl Atmosphere {
    /// The atmosphere the page describes (JSON), isard's own defaults for what it leaves out (`MapLibre`'s are written
    /// beside them in `AtmosphereOptions`)
    ///
    /// # Errors
    ///
    /// When `json` is not `AtmosphereOptions`, or one of its colors is not one
    pub fn from_json(json: &str) -> Result<Self, String> {
        let given: AtmosphereOptions = serde_json::from_str(json).map_err(|error| format!("atmosphere: {error}"))?;

        Ok(Self {
            sky: rgb("atmosphere: skyColor", given.sky_color.as_deref().unwrap_or("#9cc7ec"))?,
            horizon: rgb(
                "atmosphere: horizonColor",
                given.horizon_color.as_deref().unwrap_or("#e8f1f8"),
            )?,
            fog: rgb("atmosphere: fogColor", given.fog_color.as_deref().unwrap_or("#f2f5f8"))?,
            sky_horizon_blend: given.sky_horizon_blend.unwrap_or(0.6),
            horizon_fog_blend: given.horizon_fog_blend.unwrap_or(0.7),
            fog_ground_blend: given.fog_ground_blend.unwrap_or(0.6),
        })
    }
}

/// The color `css` of `option`, RGB and alpha (0-1); an error naming the option when it is not a CSS color
fn color(option: &str, css: &str) -> Result<[f32; 4], String> {
    parse_css_color(css)
        .map(|color| color.0.map(|channel| channel as f32))
        .ok_or_else(|| format!("{option}: \"{css}\" is not a CSS color"))
}

/// The color `css` of `option`, its alpha dropped
fn rgb(option: &str, css: &str) -> Result<[f32; 3], String> {
    color(option, css).map(|[r, g, b, _]| [r, g, b])
}

/// The halo of a CSS color, its alpha the halo's strength
fn css_halo(css: &str) -> Result<[f32; 4], String> {
    color("body: atmosphere", css).map(|halo| halo.map(|channel| channel.clamp(0.0, 1.0)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_body_whose_sizes_are_not_ones_is_refused() {
        for sizes in ["-1", "0", "1737400, \"flattening\": 1", "1737400, \"flattening\": -0.1"] {
            assert!(
                CelestialBody::from_json(&format!("{{ \"radius\": {sizes} }}")).is_err(),
                "{sizes}"
            );
        }
        assert!(CelestialBody::from_json("{ \"radius\": 1737400 }").is_ok());
    }
}
