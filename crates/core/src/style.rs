//! The styles of the feature layers (lines, circles, fills, blocks, vector tiles), shared by the engines: the floats per
//! feature given by the page, the texels of them each layer keeps (`Layout`), the zoom stops, the layer-wide style.
//! The engines upload them to the GPU, where their shaders read them.

/// Texels per feature in the style given to a layer: color, second color, size 0 (zooms, values), size 1 (zooms,
/// values), then a vector tile's feature's: the zoom range it shows over (x included to y excluded; none if y is not
/// over x), its line's blur (CSS pixels) or 1 for a landmark block in z, its line's or block's pattern's image pixels
/// per CSS pixel in w (0: none); one unused. A vector tile's fill has its pattern's place in the atlas and its pixels
/// per CSS pixel in its sizes' texels
pub const TEXELS: usize = 8;
/// Floats per feature in the style given to a layer
pub const FLOATS: usize = TEXELS * 4;
/// Where a feature's color starts among its `FLOATS` (RGBA), then its second color's
pub const COLOR: usize = 0;
/// Where its second color starts (RGBA)
pub const SECOND_COLOR: usize = 4;
/// Where its first size starts: four zooms, then its four values (a block's height)
pub const SIZE: usize = 8;
/// Where its second size starts: four zooms, then its four values (a block's base height)
pub const SIZE2: usize = 16;
/// Values from here up keep the feature's own color
pub const NO_VALUE: f32 = 1e29;
/// Texels of a ramp: the colors of the values from its lowest to its highest
pub const RAMP_TEXELS: usize = 256;

/// The texels of the style a layer keeps per feature, in this order (the texel of the given style each one is): color,
/// size 0 zooms and values, size 1 zooms and values. A layer keeps the first ones it needs, then its zoom range and its
/// second color if it has them (`Layout::texel_order`)
const ORDER: [usize; 5] = [0, 2, 3, 4, 5];

/// How many texels of the style a layer keeps per feature (see `ORDER`)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout(usize);

impl Layout {
    /// A fill's color
    pub const FILL: Self = Self(1);
    /// A line's color and width
    pub const LINE: Self = Self(3);
    /// A block's color, height and base height
    pub const EXTRUSION: Self = Self(5);
    /// A circle's colors, radius and stroke width
    pub const CIRCLE: Self = Self(6);
    /// A vector tile's feature: a circle's texels (a line's offset or a block's base height its second size) and the
    /// zoom range it shows over, before its second color
    pub const VECTOR: Self = Self(7);

    /// Texels per feature
    #[must_use]
    pub fn texels(self) -> usize {
        self.0
    }

    /// The texels of the given style this layout keeps, in order: the first of `ORDER`, then the zoom range (texel 6)
    /// and the second color (texel 1, always the last) for the layouts that have them
    fn texel_order(self) -> impl Iterator<Item = usize> {
        let own = self.0.min(ORDER.len());

        ORDER[..own]
            .iter()
            .copied()
            .chain((self.0 >= 7).then_some(6))
            .chain((self.0 >= 6).then_some(1))
    }

    /// A style as given (`FLOATS` per feature) in this layout
    #[must_use]
    pub fn pack(self, style: &[f32]) -> Vec<f32> {
        let mut packed = Vec::with_capacity(style.len() / FLOATS * self.0 * 4);

        for s in style.as_chunks::<FLOATS>().0 {
            for k in self.texel_order() {
                packed.extend_from_slice(&s[k * 4..k * 4 + 4]);
            }
        }

        packed
    }
}

/// Value of four zoom stops (zooms, then values) at a zoom, as the shaders' `stops`
#[must_use]
pub fn stops([z, v]: &[[f32; 4]; 2], zoom: f64) -> f64 {
    let zoom = zoom as f32;

    if zoom <= z[0] {
        return f64::from(v[0]);
    }
    for k in 1..4 {
        if zoom <= z[k] {
            let t = (zoom - z[k - 1]) / (z[k] - z[k - 1]).max(1e-6);

            return f64::from(v[k - 1] + (v[k] - v[k - 1]) * t);
        }
    }

    f64::from(v[3])
}

/// Four zoom stops from eight floats (zooms, then values)
#[must_use]
pub fn stops_of(s: &[f32]) -> Option<[[f32; 4]; 2]> {
    let s: &[f32; 8] = s.get(..8)?.try_into().ok()?;

    Some([[s[0], s[1], s[2], s[3]], [s[4], s[5], s[6], s[7]]])
}

/// Layer-wide style
#[derive(Clone, Copy, Debug)]
pub struct LayerStyle {
    /// Opacity as zoom stops: zooms, then values
    pub opacity: [[f32; 4]; 2],
    /// Shown from this zoom on (inclusive)
    pub min_zoom: f64,
    /// Hidden from this zoom on (exclusive)
    pub max_zoom: f64,
    /// Shown at all (the application's toggle)
    pub visible: bool,
}

impl Default for LayerStyle {
    fn default() -> Self {
        Self {
            opacity: [[0.0; 4], [1.0; 4]],
            min_zoom: 0.0,
            max_zoom: 24.0,
            visible: true,
        }
    }
}

impl LayerStyle {
    /// This style with its opacity as zoom stops read from `stops` (eight floats, as `stops_of`; finite values clamped
    /// to 0-1), kept as it is without them
    #[must_use]
    pub fn with_opacity(self, stops: Option<&[f32]>) -> Self {
        let Some([zooms, values]) = stops.and_then(stops_of) else {
            return self;
        };

        if !zooms.iter().chain(&values).all(|v| v.is_finite()) {
            return self;
        }

        Self {
            opacity: [zooms, values.map(|v| v.clamp(0.0, 1.0))],
            ..self
        }
    }

    /// Whether the layer shows at this zoom
    #[must_use]
    pub fn shows(&self, zoom: f64) -> bool {
        self.visible && zoom >= self.min_zoom && zoom < self.max_zoom
    }

    /// Whether its opacity is under 1 at some zoom
    #[must_use]
    pub fn translucent(&self) -> bool {
        self.opacity[1].iter().any(|&o| o < 1.0)
    }
}

/// Whether a style (`FLOATS` per feature) has a color with an alpha (at `alpha`: 3 the first color's, 7 the second's)
/// under 1
#[must_use]
pub fn style_translucent(style: &[f32], alpha: usize) -> bool {
    style.as_chunks::<FLOATS>().0.iter().any(|s| s[alpha] < 1.0)
}

/// Whether a ramp (RGBA bytes) has a color with an alpha under 1
#[must_use]
pub fn ramp_translucent(rgba: &[u8]) -> bool {
    rgba.as_chunks::<4>().0.iter().any(|c| c[3] < 255)
}

/// The style of `count` features before any is given: opaque black, sizes 1 at every zoom
#[must_use]
pub fn default_style(count: usize) -> Vec<f32> {
    let mut style = vec![0f32; count * FLOATS];

    for s in style.as_chunks_mut::<FLOATS>().0 {
        s[3] = 1.0;
        s[7] = 1.0;
        s[12..16].fill(1.0);
        s[20..24].fill(1.0);
    }

    style
}

/// Values as the GPU reads them: NaN and those past `NO_VALUE` to `NO_VALUE` (the feature's own color)
#[must_use]
pub fn clean_values(values: &[f32]) -> Vec<f32> {
    values
        .iter()
        .map(|&v| if v.is_nan() { NO_VALUE } else { v.min(NO_VALUE) })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stops_interpolate_linearly_and_hold_outside() {
        let s = [[10.0, 12.0, 14.0, 16.0], [1.0, 3.0, 3.0, 0.0]];

        assert_eq!(stops(&s, 5.0), 1.0);
        assert_eq!(stops(&s, 11.0), 2.0);
        assert_eq!(stops(&s, 13.0), 3.0);
        assert_eq!(stops(&s, 15.0), 1.5);
        assert_eq!(stops(&s, 20.0), 0.0);

        // Equal zooms: a step, no division by zero
        let step = [[10.0, 10.0, 10.0, 10.0], [0.0, 1.0, 1.0, 1.0]];

        assert_eq!(stops(&step, 9.0), 0.0);
        assert_eq!(stops(&step, 11.0), 1.0);
    }

    #[test]
    fn stops_of_reads_eight_floats() {
        let f = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0];

        assert_eq!(stops_of(&f), Some([[1.0, 2.0, 3.0, 4.0], [5.0, 6.0, 7.0, 8.0]]));
        assert_eq!(stops_of(&f[..7]), None);
    }

    #[test]
    fn the_default_style_is_black_and_sizes_one() {
        let s = default_style(2);

        assert_eq!(s.len(), 2 * FLOATS);
        assert_eq!(&s[FLOATS..FLOATS + 8], &[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]);
        // Zooms 0, sizes 1
        assert_eq!(&s[8..16], &[0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0]);
        assert_eq!(&s[16..24], &[0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0]);
    }

    #[test]
    fn layouts_keep_the_texels_their_layer_reads() {
        let mut style = default_style(2);

        for (k, v) in style.iter_mut().enumerate() {
            *v = k as f32;
        }

        // A line: color, width zooms, width values (texels 0, 2, 3 of each feature)
        let line = Layout::LINE.pack(&style);

        assert_eq!(line.len(), 2 * 3 * 4);
        assert_eq!(&line[..4], &[0.0, 1.0, 2.0, 3.0]);
        assert_eq!(&line[4..12], &[8.0, 9.0, 10.0, 11.0, 12.0, 13.0, 14.0, 15.0]);
        assert_eq!(line[12], 32.0);

        // A circle: its second color last; a fill: its color only
        let circle = Layout::CIRCLE.pack(&style);

        assert_eq!(circle.len(), 2 * 6 * 4);
        assert_eq!(&circle[20..24], &[4.0, 5.0, 6.0, 7.0]);
        assert_eq!(Layout::FILL.pack(&style), [0.0, 1.0, 2.0, 3.0, 32.0, 33.0, 34.0, 35.0]);
        assert_eq!(
            &Layout::EXTRUSION.pack(&style)[12..20],
            &[16.0, 17.0, 18.0, 19.0, 20.0, 21.0, 22.0, 23.0]
        );
        // A vector tile's feature: a circle's, its zoom range before its second color
        let vector = Layout::VECTOR.pack(&style);

        assert_eq!(vector.len(), 2 * 7 * 4);
        assert_eq!(&vector[20..28], &[24.0, 25.0, 26.0, 27.0, 4.0, 5.0, 6.0, 7.0]);
    }

    #[test]
    fn layers_show_in_their_zoom_range() {
        let style = LayerStyle {
            min_zoom: 10.0,
            max_zoom: 14.0,
            ..LayerStyle::default()
        };

        assert!(!style.shows(9.99) && style.shows(10.0) && style.shows(13.9) && !style.shows(14.0));
        assert!(
            !LayerStyle {
                visible: false,
                ..LayerStyle::default()
            }
            .shows(12.0)
        );
    }

    #[test]
    fn translucent_colors_are_noticed() {
        let mut style = default_style(3);

        assert!(!style_translucent(&style, 3));
        // The second color (a stroke, a vector tile's color at its last zoom) counts apart
        style[FLOATS + 7] = 0.5;
        assert!(!style_translucent(&style, 3));
        assert!(style_translucent(&style, 7));
        style[2 * FLOATS + 3] = 0.99;
        assert!(style_translucent(&style, 3));

        let mut ramp = vec![255u8; RAMP_TEXELS * 4];

        assert!(!ramp_translucent(&ramp));
        ramp[RAMP_TEXELS * 4 - 1] = 128;
        assert!(ramp_translucent(&ramp));

        let opaque = LayerStyle::default();

        assert!(!opaque.translucent());

        let fading = LayerStyle {
            opacity: [[10.0, 12.0, 12.0, 12.0], [0.0, 1.0, 1.0, 1.0]],
            ..opaque
        };

        assert!(fading.translucent());
    }

    #[test]
    fn values_not_numbers_keep_the_features_color() {
        assert_eq!(
            clean_values(&[1.0, f32::NAN, 1e30, -2.0]),
            [1.0, NO_VALUE, NO_VALUE, -2.0]
        );
    }
}
