//! Domain · networks — how a network is drawn: the style the page gives (`NetworkStyle`) and the numbers its lines
//! and halo are drawn by each frame (`LineStyle`); does not know the GPU.

use crate::feature_layers::style::ramp_of;
use crate::maplibre_style::color::{css_color, parse_css_color};
use isard_graphic_engine::scene::stops::Stops;
use serde::Deserialize;

/// A width in CSS pixels: the same at every zoom, or zoom stops `[[zoom, width], …]`, linear between them
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(untagged)]
pub enum Width {
    /// The same at every zoom
    Constant(f64),
    /// `[zoom, width]` in increasing zooms
    ByZoom(Vec<[f64; 2]>),
}

impl Width {
    /// Its four zooms, then its width at each, as the shaders' `stops` read them
    fn stops(&self) -> [[f32; 4]; 2] {
        let stops = match self {
            Self::Constant(width) => Stops::constant(*width),
            Self::ByZoom(stops) => Stops::of(stops),
        };

        [stops.zooms, stops.values]
    }
}

/// How a network is drawn (`addNetwork`'s options, `NetworkLayer.setStyle`). Read by the engine from the page's
/// object (`from_json`), given as it is by an application
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
#[cfg_attr(isard_api, api(interface))]
pub struct NetworkStyle {
    /// Line width, CSS pixels, or zoom stops `[[zoom, width], …]` (default 2)
    #[cfg_attr(isard_api, api(ts = "Size", default = "2"))]
    pub width: Width,
    /// Values above are drawn as unreached (default 1800)
    #[cfg_attr(isard_api, api(default = "1800"))]
    pub max: f64,
    /// Darker line every `contour` value units, 0 for none (default 0)
    #[cfg_attr(isard_api, api(default = "0"))]
    pub contour: f64,
    /// Opacity of the lines, 0 to 1 (default 1)
    #[cfg_attr(isard_api, api(default = "1"))]
    pub opacity: f64,
    /// Width of the halo drawn under the lines, CSS pixels or zoom stops, 0 for none (default 0): wide and faint, the
    /// reached streets add up into a heat map that fills the blocks
    #[cfg_attr(isard_api, api(ts = "Size", default = "0"))]
    pub halo: Width,
    /// Opacity of the halo at the middle of a line, fading quadratically to its sides (default 0.11)
    #[cfg_attr(isard_api, api(default = "0.11"))]
    pub halo_opacity: f64,
    /// Colors from 0 to `max`: `[[fraction of max, color], …]` (default green to red)
    #[cfg_attr(isard_api, api(ts = "Ramp | undefined"))]
    pub ramp: Option<Vec<(f64, String)>>,
    /// Color of the parts beyond `max` or unreached (default `rgba(140, 140, 140, 0.25)`)
    #[cfg_attr(isard_api, api(default = "'rgba(140, 140, 140, 0.25)'"))]
    pub unreached_color: String,
    /// Share of `max` over which the colors fade out before it, 0 to 1 (default 0)
    #[cfg_attr(isard_api, api(default = "0"))]
    pub fade: f64,
}

impl Default for NetworkStyle {
    fn default() -> Self {
        Self {
            width: Width::Constant(2.0),
            max: 1800.0,
            contour: 0.0,
            opacity: 1.0,
            halo: Width::Constant(0.0),
            halo_opacity: 0.11,
            ramp: None,
            unreached_color: "rgba(140, 140, 140, 0.25)".to_owned(),
            fade: 0.0,
        }
    }
}

/// The numbers a network's lines and halo are drawn by, as its shader reads them
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LineStyle {
    /// CSS pixels, as zoom stops (zooms, then values)
    pub width: [[f32; 4]; 2],
    /// Width of the halo, CSS pixels as zoom stops, 0 for none
    pub halo: [[f32; 4]; 2],
    /// Values above are drawn as unreached
    pub max: f32,
    /// Darker line every `contour` value units, 0 for none
    pub contour: f32,
    /// Opacity of the lines, 0-1
    pub opacity: f32,
    /// Opacity of the halo, 0-1
    pub halo_opacity: f32,
    /// Color of the unreached parts, RGBA 0-1
    pub unreached: [f32; 4],
    /// Share of the maximum over which the colors fade out before it
    pub fade: f32,
}

impl NetworkStyle {
    /// The style of the page's object as JSON (its fields left out at their defaults)
    ///
    /// # Errors
    ///
    /// The JSON is not a network's style (a field of another type, a color that is not a CSS color)
    pub fn from_json(json: &str) -> Result<Self, String> {
        let style: Self = crate::style_json::read(json).map_err(|e| format!("a network's style: {e}"))?;

        style.check_colors().map_err(|e| format!("a network's style: {e}"))?;

        Ok(style)
    }

    /// Whether its colors are CSS colors, an error naming the first that is not
    fn check_colors(&self) -> Result<(), String> {
        css_color("unreachedColor", &self.unreached_color)?;
        for (_, css) in self.ramp.iter().flatten() {
            css_color("ramp", css)?;
        }

        Ok(())
    }

    /// The numbers its lines and halo are drawn by; an unreached color that is not a CSS color is transparent
    #[must_use]
    pub fn lines(&self) -> LineStyle {
        let unreached = parse_css_color(&self.unreached_color).map_or([0.0; 4], |color| color.0);

        LineStyle {
            width: self.width.stops(),
            halo: self.halo.stops(),
            max: self.max as f32,
            contour: self.contour as f32,
            opacity: self.opacity as f32,
            halo_opacity: self.halo_opacity as f32,
            unreached: unreached.map(|channel| channel as f32),
            fade: self.fade as f32,
        }
    }

    /// Its ramp as `RAMP_TEXELS` RGBA texels from 0 to its maximum (a stop that is not a CSS color black), the first
    /// color held down to 0 and the last up to the maximum; none without one: the default ramp serves
    #[must_use]
    pub fn ramp_texels(&self) -> Option<Vec<u8>> {
        let mut stops: Vec<(f64, &str)> = self
            .ramp
            .as_ref()?
            .iter()
            .map(|(value, css)| (value.clamp(0.0, 1.0), css.as_str()))
            .collect();

        stops.sort_by(|a, b| a.0.total_cmp(&b.0));
        // `ramp_of` spreads its texels from the lowest stop to the highest
        if let (Some(&(_, first)), Some(&(_, last))) = (stops.first(), stops.last()) {
            stops.insert(0, (0.0, first));
            stops.push((1.0, last));
        }

        Some(ramp_of(stops.into_iter()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use isard_graphic_engine::renderer::feature_tables::RAMP_TEXELS;

    #[test]
    fn a_ramp_that_stops_short_keeps_its_colors_at_their_fractions() {
        let style = NetworkStyle::from_json(r##"{"ramp":[[0.9,"#ff0000"],[0.2,"#00ff00"],[0.5,"#ffff00"]]}"##)
            .expect("a style");
        let texels = style.ramp_texels().expect("a ramp");
        let at = |fraction: f64| {
            let texel = (fraction * (RAMP_TEXELS - 1) as f64).round() as usize * 4;

            [texels[texel], texels[texel + 1], texels[texel + 2]]
        };

        assert_eq!(
            [at(0.0), at(0.1), at(0.95), at(1.0)],
            [[0, 255, 0], [0, 255, 0], [255, 0, 0], [255, 0, 0]]
        );
        // The yellow at half of the maximum, within a texel
        assert!(at(0.5)[0] > 250 && at(0.5)[1] > 250, "{:?}", at(0.5));
    }

    #[test]
    fn the_page_s_defaults_are_these() {
        // What the page fills in where an option is left out (`addNetwork`), written beside each field
        let declared = include_str!("style.rs");
        let NetworkStyle {
            width: Width::Constant(width),
            max,
            contour,
            opacity,
            halo: Width::Constant(halo),
            halo_opacity,
            ramp: None,
            unreached_color,
            fade,
        } = NetworkStyle::default()
        else {
            panic!("constant widths, no ramp")
        };

        for (field, default) in [
            ("width", width.to_string()),
            ("max", max.to_string()),
            ("contour", contour.to_string()),
            ("opacity", opacity.to_string()),
            ("halo", halo.to_string()),
            ("halo_opacity", halo_opacity.to_string()),
            ("unreached_color", format!("'{unreached_color}'")),
            ("fade", fade.to_string()),
        ] {
            let written = format!("default = \"{default}\"))]\n    pub {field}: ");

            assert!(declared.contains(&written), "{written}");
        }
    }

    #[test]
    fn a_style_left_out_is_drawn_two_pixels_wide_grey_where_unreached() {
        let lines = NetworkStyle::from_json("{}").unwrap().lines();

        assert_eq!(lines.width, [[0.0; 4], [2.0; 4]]);
        assert_eq!(lines.halo, [[0.0; 4], [0.0; 4]]);
        assert_eq!(
            (lines.max, lines.contour, lines.opacity, lines.halo_opacity),
            (1800.0, 0.0, 1.0, 0.11)
        );
        // What the page's `parseColor` gave for the default, before the engine read the style itself: 140 of 255
        let grey = (140.0f64 / 255.0) as f32;

        assert_eq!(lines.unreached, [grey, grey, grey, 0.25]);
        assert_eq!(lines.fade.to_bits(), 0f32.to_bits());
    }

    #[test]
    fn widths_follow_zoom_stops_the_last_repeated() {
        let json = r##"{ "width": [[10, 1], [14, 3], [18, 8]], "halo": 12, "haloOpacity": 0.4, "unreachedColor": "#336699" }"##;
        let lines = NetworkStyle::from_json(json).unwrap().lines();

        assert_eq!(lines.width, [[10.0, 14.0, 18.0, 18.0], [1.0, 3.0, 8.0, 8.0]]);
        assert_eq!(lines.halo, [[0.0; 4], [12.0; 4]]);
        assert_eq!(lines.halo_opacity.to_bits(), 0.4f32.to_bits());
        assert_eq!(lines.unreached, [0.2, 0.4, 0.6, 1.0]);
        assert_eq!(
            NetworkStyle::from_json(r#"{ "max": "far" }"#).unwrap_err(),
            "a network's style: max: invalid type: string \"far\", expected f64"
        );
    }

    #[test]
    fn a_color_that_is_not_one_is_refused_with_its_option() {
        for json in [
            r#"{ "unreachedColor": "nocolor" }"#,
            r##"{ "ramp": [[0, "#fff"], [1, "nocolor"]] }"##,
        ] {
            let option = if json.contains("ramp") {
                "ramp"
            } else {
                "unreachedColor"
            };

            assert_eq!(
                NetworkStyle::from_json(json).unwrap_err(),
                format!("a network's style: {option}: \"nocolor\" is not a CSS color")
            );
        }
    }

    #[test]
    fn a_ramp_is_its_colors_over_256_texels() {
        let json = r##"{ "ramp": [[0, "#00a86b"], [0.5, "#ffd23f"], [1, "#e8384f"]] }"##;
        let texels = NetworkStyle::from_json(json).unwrap().ramp_texels().unwrap();
        let texel = |i: usize| [texels[i * 4], texels[i * 4 + 1], texels[i * 4 + 2], texels[i * 4 + 3]];

        // The texels the page gave for this ramp when it made them
        assert_eq!(texels.len(), 1024);
        assert_eq!(texel(0), [0, 168, 107, 255]);
        assert_eq!(texel(64), [128, 189, 85, 255]);
        assert_eq!(texel(127), [254, 210, 63, 255]);
        assert_eq!(texel(128), [255, 209, 63, 255]);
        assert_eq!(texel(200), [242, 122, 72, 255]);
        assert_eq!(texel(255), [232, 56, 79, 255]);
        assert!(NetworkStyle::default().ramp_texels().is_none());
    }
}
