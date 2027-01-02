//! Domain · lidar — a point cloud's style apart from its points: how they are colored and sized, as the page and the
//! application give it (`PointCloudStyle`, read from the page's object as JSON), the numbers drawn from it
//! (`PointStyle`) and the look drawn (`PointStyle::look`). The default class of each ASPRS and
//! `LiDAR HD` code, the default ramp of the altitudes, the textures the engines draw them from (256 RGBA texels each),
//! and the range of the intensities read from the first points.

use crate::maplibre_style::color::{css_color, parse_css_color};
use isard_graphic_engine::renderer::feature_tables::RAMP_TEXELS;
use isard_graphic_engine::renderer::meshes::vertices::points::{INTENSITY, STRIDE};
use serde::Deserialize;
use std::collections::BTreeMap;

// `points.wgsl` reads these numbers
/// What the points are colored by
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(isard_api, api(union, rename_all = "lowercase"))]
pub enum PointColor {
    /// Their own colors (files with colors)
    Rgb = 0,
    /// Their class (`classifications`)
    Classification = 1,
    /// Their altitude, on `elevationRamp` over `elevationRange`
    Elevation = 2,
    /// Their intensity, grey over `intensityRange`
    Intensity = 3,
}

/// How the points are sized
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(isard_api, api(rename_all = "lowercase"))]
pub enum SizeMode {
    /// The spacing of the points of the finest level drawn there, at their distance: the nearer, the larger, no gap
    #[default]
    Adaptive,
    /// `pointSize` everywhere
    Fixed,
}

/// The shape of a point
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(isard_api, api(rename_all = "lowercase"))]
pub enum Shape {
    /// A disc
    #[default]
    Circle,
    /// A square
    Square,
}

/// Eye-Dome Lighting: on or off, or tuned
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(untagged)]
#[cfg_attr(isard_api, api(union))]
pub enum Edl {
    /// On (strength 1, radius 1.4 CSS pixels) or off
    Enabled(bool),
    /// On, tuned
    Tuned(EdlStyle),
}

impl Default for Edl {
    fn default() -> Self {
        Self::Enabled(false)
    }
}

/// How Eye-Dome Lighting is tuned
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq)]
#[cfg_attr(isard_api, api(interface))]
pub struct EdlStyle {
    /// How dark the edges are (default 1)
    pub strength: Option<f64>,
    /// CSS pixels: how far the neighbours are read (default 1.4)
    pub radius: Option<f64>,
}

/// How far Eye-Dome Lighting reads the neighbours, unless the style says (CSS pixels): the default of Potree's viewer
const EDL_RADIUS: f64 = 1.4;

/// The look of a class of points
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[cfg_attr(isard_api, api(interface))]
pub struct ClassStyle {
    /// CSS color
    pub color: Option<String>,
    /// false hides the class
    pub visible: Option<bool>,
}

/// How a point cloud's points are drawn and loaded: `addPointCloud`'s options, `setStyle`'s (some of it, the rest
/// kept). Read by the engine from the page's object (`from_json`), given as it is by an application
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
#[cfg_attr(isard_api, api(interface))]
pub struct PointCloudStyle {
    /// By RGB (files with colors), class (the ASPRS palette, `classifications`), altitude (`elevationRamp` over
    /// `elevationRange`) or intensity (grey over `intensityRange`). Default: RGB when the file has colors, else class
    pub color_by: Option<PointColor>,
    /// CSS pixels: the size of the points, or the smallest with `sizeMode: 'adaptive'` (default 2)
    #[cfg_attr(isard_api, api(default = "2"))]
    pub point_size: f64,
    /// CSS pixels: the largest adaptive size (default 4)
    #[cfg_attr(isard_api, api(default = "4"))]
    pub max_point_size: f64,
    /// `'adaptive'` (default): the spacing of the points of the finest level drawn there, at their distance (the
    /// nearer, the larger, no gap); `'fixed'`: `pointSize` everywhere
    #[cfg_attr(isard_api, api(default = "'adaptive'"))]
    pub size_mode: SizeMode,
    /// `'circle'` (default) or `'square'`
    #[cfg_attr(isard_api, api(default = "'circle'"))]
    pub shape: Shape,
    /// Eye-Dome Lighting: points shaded by the depth of their neighbours on screen, their relief read without normals
    /// nor colors (default false; `strength` 1, `radius` 1.4 CSS pixels)
    #[cfg_attr(isard_api, api(default = "false"))]
    pub edl: Edl,
    /// Colors and visibility by class code, over the defaults (ASPRS, and IGN's `LiDAR HD` classes 64 to 67; the noise
    /// 7 and 18 and the artefacts 65 hidden): `{ 2: { color: '#a0522d' }, 66: { visible: false } }`
    #[cfg_attr(isard_api, api(default = "{}"))]
    pub classifications: BTreeMap<u8, ClassStyle>,
    /// Altitudes (metres, the file's vertical datum) mapped onto the ramp; default the file's lowest and highest
    #[cfg_attr(isard_api, api(ts = "[min: number, max: number]"))]
    pub elevation_range: Option<[f64; 2]>,
    /// Colors from the lowest altitude to the highest: blue, green, yellow, orange, red by default
    #[cfg_attr(isard_api, api(ts = "Ramp"))]
    pub elevation_ramp: Option<Vec<(f64, String)>>,
    /// Intensities mapped from black to white; default the bulk of the first node's (2nd to 98th percentile)
    #[cfg_attr(isard_api, api(ts = "[min: number, max: number]"))]
    pub intensity_range: Option<[f64; 2]>,
    /// CSS pixels: a node is refined while the spacing of its points covers more on screen (default 1.5; lower is finer
    /// and heavier)
    #[cfg_attr(isard_api, api(default = "1.5"))]
    pub max_screen_space_error: f64,
    /// Points drawn at most, the nearest and the coarsest first (default 3 000 000)
    #[cfg_attr(isard_api, api(default = "3_000_000"))]
    pub point_budget: f64,
}

impl Default for PointCloudStyle {
    fn default() -> Self {
        Self {
            color_by: None,
            point_size: 2.0,
            max_point_size: 4.0,
            size_mode: SizeMode::Adaptive,
            shape: Shape::Circle,
            edl: Edl::default(),
            classifications: BTreeMap::new(),
            elevation_range: None,
            elevation_ramp: None,
            intensity_range: None,
            max_screen_space_error: 1.5,
            point_budget: 3_000_000.0,
        }
    }
}

impl PointCloudStyle {
    /// The style of the page's object as JSON (its fields left out at their defaults)
    ///
    /// # Errors
    ///
    /// The JSON is not a point cloud's style (a field of another type, a color by something unknown, a color that is not
    /// a CSS color)
    pub fn from_json(json: &str) -> Result<Self, String> {
        let style: Self = crate::style_json::read(json).map_err(|e| format!("a point cloud's style: {e}"))?;

        style
            .check_colors()
            .map_err(|e| format!("a point cloud's style: {e}"))?;

        Ok(style)
    }

    /// Whether its classes and its ramp are given CSS colors, an error naming the first that is not
    fn check_colors(&self) -> Result<(), String> {
        for (code, class) in &self.classifications {
            if let Some(css) = &class.color {
                css_color(&format!("classifications {code}: color"), css)?;
            }
        }
        for (_, css) in self.elevation_ramp.iter().flatten() {
            css_color("elevationRamp", css)?;
        }

        Ok(())
    }

    /// The numbers its points are drawn and loaded by: a size out of its range, or a budget, at its default
    #[must_use]
    pub fn points(&self) -> PointStyle {
        let defaults = Self::default();
        let positive = |v: f64, default: f64| Some(v).filter(|v| v.is_finite() && *v > 0.0).unwrap_or(default);
        let range = |range: Option<[f64; 2]>| range.unwrap_or([f64::NAN; 2]);
        let edl = match self.edl {
            Edl::Enabled(false) => (0.0, EDL_RADIUS),
            Edl::Enabled(true) => (1.0, EDL_RADIUS),
            Edl::Tuned(tuned) => (
                tuned.strength.filter(|v| v.is_finite() && *v >= 0.0).unwrap_or(1.0),
                tuned.radius.map_or(EDL_RADIUS, |r| positive(r, EDL_RADIUS).min(8.0)),
            ),
        };

        PointStyle {
            color: self.color_by,
            size: positive(self.point_size, defaults.point_size).min(64.0),
            max_size: positive(self.max_point_size, defaults.max_point_size).min(64.0),
            adaptive: self.size_mode == SizeMode::Adaptive,
            round: self.shape == Shape::Circle,
            edl,
            elevation: range(self.elevation_range),
            intensity: range(self.intensity_range),
            max_error: positive(self.max_screen_space_error, defaults.max_screen_space_error),
            budget: positive(self.point_budget, defaults.point_budget).min(1e9) as u64,
        }
    }

    /// The colors of the 256 classes (RGBA, alpha 0 hides one): the defaults, its classes over them
    #[must_use]
    pub fn palette(&self) -> Vec<u8> {
        (0..=255u8)
            .flat_map(|code| {
                let base = default_class(code);
                let own = self.classifications.get(&code);
                let color = own.and_then(|own| own.color.as_deref()).map_or(base.color, css_rgb);
                let visible = own.and_then(|own| own.visible).unwrap_or(base.visible);
                let [r, g, b] = color;

                [r, g, b, if visible { 255 } else { 0 }]
            })
            .collect()
    }

    /// Its ramp of the altitudes as 256 RGBA texels, from its lowest value to its highest (`ELEVATION_RAMP` by default)
    #[must_use]
    pub fn ramp(&self) -> Vec<u8> {
        let Some(ramp) = &self.elevation_ramp else {
            return ramp_texels(&ELEVATION_RAMP);
        };
        let mut stops: Vec<(f64, [f64; 4])> = ramp
            .iter()
            .map(|(value, css)| (*value, parse_css_color(css).map_or([0.0, 0.0, 0.0, 1.0], |c| c.0)))
            .collect();

        stops.sort_by(|a, b| a.0.total_cmp(&b.0));

        isard_data::style::ramp_texels(&stops, RAMP_TEXELS)
    }
}

/// A CSS color's bytes; black if the text is not one (as the page's colors)
fn css_rgb(css: &str) -> [u8; 3] {
    let [r, g, b, _] = parse_css_color(css).map_or([0.0, 0.0, 0.0, 1.0], |c| c.0);

    [r, g, b].map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8)
}

/// How a point cloud's points are drawn and loaded, in numbers (`PointCloudStyle::points`)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointStyle {
    /// What their color comes from; none: their own colors when the files have some, else their class
    pub color: Option<PointColor>,
    /// CSS pixels: the size, or the smallest with `adaptive`
    pub size: f64,
    /// CSS pixels: the largest with `adaptive`
    pub max_size: f64,
    /// Sizes following the spacing of the points (from `size` to `max_size`), else fixed at `size`
    pub adaptive: bool,
    /// Discs rather than squares
    pub round: bool,
    /// Eye-Dome Lighting: strength (0: off) and radius (CSS pixels)
    pub edl: (f64, f64),
    /// Altitudes mapped onto the ramp: NaN for the files' (their headers' z)
    pub elevation: [f64; 2],
    /// Intensities mapped onto the ramp: NaN for the first node's
    pub intensity: [f64; 2],
    /// Spacing of the points (CSS pixels) above which a node is refined
    pub max_error: f64,
    /// Points drawn at most
    pub budget: u64,
}

impl Default for PointStyle {
    /// The numbers of a style that says nothing
    fn default() -> Self {
        PointCloudStyle::default().points()
    }
}

impl PointStyle {
    /// How the points look in this style: colored by their own colors when the files have some (`rgb`), else by
    /// class, unless the style says; the range of the ramp the style's, else the files' altitudes (`altitudes`, metres:
    /// 0 to 100 without) or the first node's intensities (`intensities`: the whole of 16 bits without)
    #[must_use]
    pub fn look(&self, rgb: bool, altitudes: Option<[f64; 2]>, intensities: Option<[f64; 2]>) -> PointLook {
        let color = self.color.unwrap_or(if rgb {
            PointColor::Rgb
        } else {
            PointColor::Classification
        });
        let given = |range: [f64; 2], fallback: [f64; 2]| {
            if range.iter().all(|v| v.is_finite()) {
                range
            } else {
                fallback
            }
        };
        let range = match color {
            PointColor::Elevation => given(self.elevation, altitudes.unwrap_or([0.0, 100.0])),
            PointColor::Intensity => given(self.intensity, intensities.unwrap_or([0.0, 65535.0])),
            PointColor::Rgb | PointColor::Classification => [0.0, 1.0],
        };

        PointLook {
            color,
            size: self.size,
            max_size: self.max_size,
            adaptive: self.adaptive,
            round: self.round,
            range,
        }
    }
}

/// How the points of a layer look
#[derive(Clone, Copy, Debug)]
pub struct PointLook {
    /// What their color comes from
    pub color: PointColor,
    /// CSS pixels: the size, or the smallest with `adaptive`
    pub size: f64,
    /// CSS pixels: the largest with `adaptive`
    pub max_size: f64,
    /// Sizes following the spacing of the points (from `size` to `max_size`), else fixed at `size`
    pub adaptive: bool,
    /// Discs rather than squares
    pub round: bool,
    /// The altitudes (metres) or intensities mapped onto the ramp, lowest to highest
    pub range: [f64; 2],
}

/// How a class is drawn: its color, and whether it is
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Class {
    /// RGB
    pub color: [u8; 3],
    /// Drawn, else hidden
    pub visible: bool,
}

/// A class not listed (`CLASSIFICATIONS`): light grey, drawn
pub const UNLISTED: Class = Class {
    color: [0xc8, 0xc8, 0xc8],
    visible: true,
};

/// Shorthand for the table
const fn class(rgb: u32, visible: bool) -> Class {
    Class {
        color: [(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8],
        visible,
    }
}

/// The default classes: ASPRS LAS 1.4, then IGN's `LiDAR HD` (64 permanent structures, 65 artefacts, 66 virtual points,
/// 67 miscellaneous buildings); the noise (7, 18) and the artefacts hidden. The colors are isard's own
pub const CLASSIFICATIONS: [(u8, Class); 23] = [
    // Never classified
    (0, class(0xa6_a6a6, true)),
    // Unclassified
    (1, class(0xc8_c8c8, true)),
    // Ground
    (2, class(0xb0_8458, true)),
    // Low vegetation
    (3, class(0x9c_cc65, true)),
    // Medium vegetation
    (4, class(0x5a_a83f, true)),
    // High vegetation
    (5, class(0x2e_7d32, true)),
    // Building
    (6, class(0xe5_7352, true)),
    // Low noise
    (7, class(0xff_00ff, false)),
    // Model key point (reserved in LAS 1.4)
    (8, class(0xff_0000, true)),
    // Water
    (9, class(0x3d_8fd6, true)),
    // Rail
    (10, class(0x8e_6bb0, true)),
    // Road
    (11, class(0x7a_7a7a, true)),
    // Overlap (reserved in LAS 1.4)
    (12, class(0xff_e680, true)),
    // Wire guard
    (13, class(0xff_ff00, true)),
    // Wire conductor
    (14, class(0xff_c800, true)),
    // Transmission tower
    (15, class(0xc8_9600, true)),
    // Wire connector
    (16, class(0xff_9632, true)),
    // Bridge deck
    (17, class(0xb4_8cc8, true)),
    // High noise
    (18, class(0xff_00ff, false)),
    // Permanent structure
    (64, class(0x8c_6e5a, true)),
    // Artefact
    (65, class(0xff_00ff, false)),
    // Virtual point
    (66, class(0x5a_6ec8, true)),
    // Miscellaneous building
    (67, class(0xe6_966e, true)),
];

/// The default ramp of the altitudes, low to high: a value and its RGBA (`ColorBrewer`'s `Spectral` in five classes,
/// reversed: blue low, red high)
pub const ELEVATION_RAMP: [(f64, [u8; 4]); 5] = [
    (0.0, [0x2b, 0x83, 0xba, 0xff]),
    (0.25, [0xab, 0xdd, 0xa4, 0xff]),
    (0.5, [0xff, 0xff, 0xbf, 0xff]),
    (0.75, [0xfd, 0xae, 0x61, 0xff]),
    (1.0, [0xd7, 0x19, 0x1c, 0xff]),
];

/// The default class of a code
#[must_use]
pub fn default_class(code: u8) -> Class {
    CLASSIFICATIONS
        .iter()
        .find(|(c, _)| *c == code)
        .map_or(UNLISTED, |(_, class)| *class)
}

/// A ramp of byte colors as 256 RGBA texels from its lowest value to its highest, each stop's color reached at its
/// value and interpolated between (`isard_data::style::ramp_texels`)
#[must_use]
pub fn ramp_texels(ramp: &[(f64, [u8; 4])]) -> Vec<u8> {
    let stops: Vec<(f64, [f64; 4])> = ramp
        .iter()
        .map(|&(value, rgba)| (value, rgba.map(|c| f64::from(c) / 255.0)))
        .collect();

    isard_data::style::ramp_texels(&stops, RAMP_TEXELS)
}

/// The 2nd and 98th percentiles of the intensities of vertices (to 16 units): the range the intensities are mapped on
#[must_use]
pub fn intensity_range(vertices: &[u8]) -> Option<[f64; 2]> {
    let mut histogram = vec![0u32; 4096];
    let mut count = 0u32;

    for v in vertices.as_chunks::<STRIDE>().0 {
        histogram[usize::from(u16::from_le_bytes([v[INTENSITY], v[INTENSITY + 1]]) >> 4)] += 1;
        count += 1;
    }
    if count == 0 {
        return None;
    }

    let at = |q: f64| {
        let target = (f64::from(count - 1) * q).round() as u32;
        let mut seen = 0;
        let bin = histogram.iter().position(|&n| {
            seen += n;

            seen > target
        });

        f64::from(bin.unwrap_or(0) as u32 * 16)
    };
    let (lo, hi) = (at(0.02), at(0.98));

    Some([lo, if hi > lo { hi } else { lo + 16.0 }])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_style_read_from_the_page_s_object() {
        let style = PointCloudStyle::from_json(
            r##"{"colorBy":"elevation","pointSize":3,"maxPointSize":10,"sizeMode":"fixed","shape":"circle",
                "edl":{"strength":1.5,"radius":2},"elevationRange":[30,90],"maxScreenSpaceError":4,
                "pointBudget":1000000,"classifications":{"2":{"color":"#ff0000"},"6":{"visible":false}}}"##,
        )
        .unwrap();
        let s = style.points();

        assert_eq!(s.color, Some(PointColor::Elevation));
        assert_eq!((s.size, s.max_size, s.adaptive, s.round), (3.0, 10.0, false, true));
        assert_eq!(s.edl, (1.5, 2.0));
        assert_eq!(s.elevation, [30.0, 90.0]);
        assert!(s.intensity[0].is_nan());
        assert_eq!((s.max_error, s.budget), (4.0, 1_000_000));
        assert_eq!(style.classifications[&2].color.as_deref(), Some("#ff0000"));

        // EDL on by a boolean: its strength and radius the defaults
        assert_eq!(
            PointCloudStyle::from_json(r#"{"edl":true}"#).unwrap().points().edl,
            (1.0, 1.4)
        );
        assert!(PointCloudStyle::from_json(r#"{"colorBy":"height"}"#).is_err());
    }

    #[test]
    fn an_option_of_another_type_is_refused_by_its_name() {
        assert_eq!(
            PointCloudStyle::from_json(r#"{"classifications":{"2":{"visible":false}},"pointSize":"3"}"#).unwrap_err(),
            "a point cloud's style: pointSize: invalid type: string \"3\", expected f64"
        );
    }

    #[test]
    fn the_page_s_defaults_are_these() {
        // What the page fills in where an option is left out (`addPointCloud`), written beside each field
        let source = include_str!("style.rs");
        let declared = source.split("#[cfg(test)]").next().unwrap();
        let defaults: Vec<(&str, &str)> = declared
            .split("api(default = \"")
            .skip(1)
            .filter_map(|rest| {
                let (default, field) = rest.split_once("\"))]\n    pub ")?;

                Some((field.split_once(':')?.0, default))
            })
            .collect();

        assert_eq!(defaults.len(), 8);
        for (field, default) in defaults {
            let mut words = field.split('_');
            let first = words.next().unwrap();
            let option: String = std::iter::once(first.to_owned())
                .chain(words.map(|word| word[..1].to_uppercase() + &word[1..]))
                .collect();
            let value = default.replace('\'', "\"").replace('_', "");
            let style = PointCloudStyle::from_json(&format!("{{\"{option}\":{value}}}")).unwrap();

            assert_eq!(style, PointCloudStyle::default(), "{option}");
        }
    }

    #[test]
    fn a_color_that_is_not_one_is_refused_with_its_option() {
        let refused = |json: &str| PointCloudStyle::from_json(json).unwrap_err();

        assert_eq!(
            refused(r#"{"classifications":{"6":{"color":"nocolor"}}}"#),
            "a point cloud's style: classifications 6: color: \"nocolor\" is not a CSS color"
        );
        assert_eq!(
            refused(r##"{"elevationRamp":[[0,"#fff"],[9,"nocolor"]]}"##),
            "a point cloud's style: elevationRamp: \"nocolor\" is not a CSS color"
        );
    }

    #[test]
    fn nothing_given_or_out_of_range_the_defaults() {
        let d = PointCloudStyle::from_json("{}").unwrap().points();

        assert_eq!(d.color, None);
        assert_eq!(
            (d.size, d.max_size, d.edl, d.max_error, d.budget),
            (2.0, 4.0, (0.0, 1.4), 1.5, 3_000_000)
        );

        let wrong = PointCloudStyle {
            point_size: -2.0,
            max_point_size: f64::NAN,
            point_budget: -5.0,
            ..PointCloudStyle::default()
        }
        .points();

        assert_eq!((wrong.size, wrong.max_size, wrong.budget), (2.0, 4.0, 3_000_000));
    }

    #[test]
    fn a_look_by_the_files_colors_unless_the_style_says() {
        let style = PointStyle::default();

        assert_eq!(style.look(true, None, None).color, PointColor::Rgb);
        assert_eq!(style.look(false, None, None).color, PointColor::Classification);

        let by_altitude = PointStyle {
            color: Some(PointColor::Elevation),
            ..style
        };

        assert_eq!(by_altitude.look(true, Some([10.0, 50.0]), None).range, [10.0, 50.0]);
        assert_eq!(by_altitude.look(true, None, None).range, [0.0, 100.0]);

        let by_intensity = PointStyle {
            color: Some(PointColor::Intensity),
            intensity: [100.0, 200.0],
            ..style
        };

        assert_eq!(by_intensity.look(true, None, Some([0.0, 16.0])).range, [100.0, 200.0]);
    }

    #[test]
    fn a_palette_its_classes_over_the_defaults() {
        let style =
            PointCloudStyle::from_json(r##"{"classifications":{"2":{"color":"#ff0000"},"6":{"visible":false}}}"##)
                .unwrap();
        let p = style.palette();

        assert_eq!(p.len(), 1024);
        assert_eq!(&p[8..12], &[255, 0, 0, 255]);
        assert_eq!(&p[24..28], &[0xe5, 0x73, 0x52, 0]);
        assert_eq!(&p[7 * 4 + 3], &0, "the noise hidden");
        assert_eq!(
            &p[200 * 4..200 * 4 + 4],
            &[0xc8, 0xc8, 0xc8, 255],
            "a class not listed grey"
        );

        // Each default class its color's bytes
        let defaults = PointCloudStyle::default().palette();

        for (code, class) in CLASSIFICATIONS {
            let at = usize::from(code) * 4;

            assert_eq!(defaults[at..at + 3], class.color, "class {code}");
        }
    }

    #[test]
    fn a_ramp_from_its_lowest_stop_to_its_highest() {
        let texels = ramp_texels(&ELEVATION_RAMP);

        assert_eq!(texels.len(), 1024);
        assert_eq!(&texels[..4], &[0x2b, 0x83, 0xba, 0xff]);
        assert_eq!(&texels[1020..], &[0xd7, 0x19, 0x1c, 0xff]);
        assert_eq!(ramp_texels(&[(5.0, [10, 20, 30, 255])])[..4], [10, 20, 30, 255]);
        assert_eq!(PointCloudStyle::default().ramp(), texels);

        // The page's CSS colors, in any order
        let given = PointCloudStyle {
            elevation_ramp: Some(vec![(1.0, "white".into()), (0.0, "#000".into())]),
            ..PointCloudStyle::default()
        }
        .ramp();

        assert_eq!(
            (&given[..4], &given[1020..]),
            (&[0, 0, 0, 255][..], &[255, 255, 255, 255][..])
        );
    }

    #[test]
    fn intensities_range_over_their_bulk() {
        let mut v = Vec::new();

        for i in 0..1000u16 {
            let mut vertex = [0u8; STRIDE];

            vertex[INTENSITY..INTENSITY + 2].copy_from_slice(&(if i == 999 { 60_000 } else { i }).to_le_bytes());
            v.extend(vertex);
        }

        let [lo, hi] = intensity_range(&v).unwrap();

        assert!((lo - 16.0).abs() < 1.0 && (hi - 976.0).abs() < 1.0, "{lo} {hi}");
        assert_eq!(intensity_range(&[]), None);
        assert_eq!(intensity_range(&[0; STRIDE]), Some([0.0, 16.0]));
    }
}
