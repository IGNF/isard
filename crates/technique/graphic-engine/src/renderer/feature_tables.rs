//! What the feature layers (lines, circles, fills, volumes, extrusions, the vector tiles) share on the GPU: the style
//! of each feature in tables, read by their shaders, so that restyling, recoloring or filtering thousands of features
//! is one texture write and never touches the geometry.
//!
//! - The styles: the RGBA32F texels of each feature's style its layer needs (`Layout`), packed from the floats a layer
//!   is given per feature (`FLOATS`) or, for a vector tile, by `renderer::feature_texels`.
//! - A value per feature (R32F), turned into a color by the layer's ramp when it has one; from `NO_VALUE` up (or NaN)
//!   the feature keeps its own color.
//! - A visibility mask (R8): the filter.
//!
//! Layer-wide, in a uniform: an opacity given as zoom stops (`isard_data::style::layer::LayerStyle`), the zoom, the
//! ramp's range. The layers drawing them hold a `FeatureTables` each, or one per batch or tile; its group is described
//! (`bindings`) and made by the backend.

use isard_data::style::layer::LayerStyle;
use isard_rhi::memory::{Buffer, Gpu, Group, Table, TableFormat};

/// Texels per feature in the style given to a layer: color, second color, size 0 (zooms, values), size 1 (zooms,
/// values); two unused. A vector tile's features are styled apart, per primitive (`isard_data::style`), and packed by
/// `renderer::feature_texels`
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
/// size 0 zooms and values, size 1 zooms and values. A layer keeps the first ones it needs, then its second color if it
/// has one (`Layout::texel_order`)
const ORDER: [usize; 5] = [0, 2, 3, 4, 5];

/// How many texels of the style a layer keeps per feature (see `ORDER`)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout(usize);

impl Layout {
    /// A fill's color
    pub const FILL: Self = Self(crate::shaders::FILL_TEXELS);
    /// A line's color and width
    pub const LINE: Self = Self(crate::shaders::LINE_TEXELS);
    /// A block's color, height and base height
    pub const EXTRUSION: Self = Self(crate::shaders::EXTRUSION_TEXELS);
    /// A circle's colors, radius and stroke width
    pub const CIRCLE: Self = Self(crate::shaders::CIRCLE_TEXELS);
    /// A vector tile's feature: packed by `renderer::feature_texels`, never from `FLOATS`
    pub const VECTOR: Self = Self(crate::renderer::FEATURE_TEXELS);
    /// Texels per feature
    #[must_use]
    pub fn texels(self) -> usize {
        self.0
    }

    /// The texels of the given style this layout keeps, in order: the first of `ORDER`, then the second color (texel 1,
    /// always the last) for the layouts that have it
    fn texel_order(self) -> impl Iterator<Item = usize> {
        let own = self.0.min(ORDER.len());

        ORDER[..own].iter().copied().chain((self.0 >= 6).then_some(1))
    }

    /// A style as given (`FLOATS` per feature) in this layout; not a vector tile's (`VECTOR`)
    #[must_use]
    pub fn pack(self, style: &[f32]) -> Vec<f32> {
        debug_assert_ne!(
            self,
            Self::VECTOR,
            "a vector tile's texels are packed by `feature_texels`"
        );

        let mut packed = Vec::with_capacity(style.len() / FLOATS * self.0 * 4);

        for s in style.as_chunks::<FLOATS>().0 {
            for k in self.texel_order() {
                packed.extend_from_slice(&s[k * 4..k * 4 + 4]);
            }
        }

        packed
    }
}

/// Whether a style (`FLOATS` per feature) has a color with an alpha (at `alpha`: 3 the first color's, 7 the second's)
/// under 1
#[must_use]
pub fn style_translucent(style: &[f32], alpha: usize) -> bool {
    style.as_chunks::<FLOATS>().0.iter().any(|s| s[alpha] < 1.0)
}

/// The most the two sizes of a feature of a style (`FLOATS` per feature) add up to, whatever the zoom
fn largest_sizes(style: &[f32]) -> f32 {
    let largest = |values: &[f32]| values.iter().copied().fold(0.0, f32::max);

    style
        .as_chunks::<FLOATS>()
        .0
        .iter()
        .map(|s| largest(&s[SIZE + 4..SIZE + 8]) + largest(&s[SIZE2 + 4..SIZE2 + 8]))
        .fold(0.0, f32::max)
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

/// The layer's uniforms, as `features.wgsl` reads them
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct FeatureUniforms {
    opacity_zooms: [f32; 4],
    opacity_values: [f32; 4],
    ramp: [f32; 4],
    misc: [f32; 4],
}

impl FeatureUniforms {
    /// At this zoom and pixel ratio, for a layer-wide style (a layer's, or a vector tile's sublayer's) and a ramp's
    /// range (None: colors without a ramp); `zoom_colors`: the colors follow the zoom (the vector tiles' features)
    #[must_use]
    pub fn new(zoom: f64, pixel_ratio: f64, layer: &LayerStyle, ramp: Option<(f32, f32)>, zoom_colors: bool) -> Self {
        let (lo, hi, on) = ramp.map_or((0.0, 1.0, 0.0), |(lo, hi)| (lo, hi, 1.0));

        Self {
            opacity_zooms: layer.opacity[0],
            opacity_values: layer.opacity[1],
            ramp: [lo, hi, on, zoom as f32],
            misc: [pixel_ratio as f32, if zoom_colors { 1.0 } else { 0.0 }, 0.0, 0.0],
        }
    }
}

/// The feature tables of a layer and its uniforms, by handle (`isard_rhi::memory`); their group made by the backend
/// (`group`)
pub struct FeatureTables {
    /// Number of features, the size of each per-feature table
    pub count: usize,
    layout: Layout,
    styles: Table,
    values: Table,
    mask: Table,
    ramp: Table,
    uniforms: Buffer,
    ramp_range: Option<(f32, f32)>,
    /// A feature's color or the ramp has an alpha under 1 (`colors_translucent`)
    translucent_style: bool,
    translucent_ramp: bool,
    /// The most a feature's two sizes add up to, at any zoom (`largest_sizes`)
    largest_sizes: f32,
    /// Per feature: its color or its second color (the one it moves to with the zoom, a vector tile's: opaque at a
    /// tile's first zoom, maybe translucent at its last) has an alpha under 1 (`zoom_colors_translucent_in`)
    translucent: Vec<bool>,
    /// Per feature, its two colors' bits folded into one number: whether a run of features' colors differ
    /// (`colors_vary_in`)
    color_keys: Vec<u64>,
    /// The features' colors differ (one from another, or a value through the ramp)
    varied_colors: bool,
    /// The layer-wide style (opacity stops, zoom range, visibility)
    pub layer: LayerStyle,
    /// Counts the writes of its tables (`version`)
    version: std::cell::Cell<u64>,
}

impl FeatureTables {
    /// Tables for `count` features styled as `layout` says: black, size 1, visible, no value
    ///
    /// # Errors
    ///
    /// When a table needs more rows than the GPU's largest texture
    pub fn new(gpu: &dyn Gpu, count: usize, layout: Layout) -> Result<Self, String> {
        let styles = gpu.table(TableFormat::Rgba32Float, count.saturating_mul(layout.texels()))?;
        let values = gpu.table(TableFormat::R32Float, count)?;
        let mask = gpu.table(TableFormat::R8, count)?;
        let ramp = gpu.table(TableFormat::Rgba8, RAMP_TEXELS)?;
        let uniforms = gpu.uniforms(size_of::<FeatureUniforms>() as u64);
        let mut features = Self {
            count,
            layout,
            styles,
            values,
            mask,
            ramp,
            uniforms,
            ramp_range: None,
            translucent_style: false,
            translucent_ramp: false,
            largest_sizes: 0.0,
            translucent: vec![false; count],
            color_keys: vec![0; count],
            varied_colors: false,
            layer: LayerStyle::default(),
            version: std::cell::Cell::new(0),
        };

        if layout == Layout::VECTOR {
            // Opaque black until the tile's styles are given
            features.set_texels(gpu, &vec![[0.0, 0.0, 0.0, 1.0]; count * layout.texels()]);
        } else {
            features.set_style(gpu, &default_style(count));
        }
        features.set_values(gpu, &vec![NO_VALUE; count]);
        features.set_mask(gpu, &vec![255u8; count]);

        Ok(features)
    }

    /// `FLOATS` per feature: color (RGBA 0-1), second color, then two sizes as stops: four zooms, four values each.
    /// What the layout keeps of it is written
    pub fn set_style(&mut self, gpu: &dyn Gpu, style: &[f32]) {
        self.version.set(self.version.get().wrapping_add(1));

        let given = &style[..(style.len() / FLOATS).min(self.count) * FLOATS];
        // The features past the style given keep theirs, and whether one of them was translucent
        let translucent = style_translucent(given, 3);
        let kept = given.len() < self.count * FLOATS;
        let colors = given.as_chunks::<FLOATS>().0;
        let first = colors.first().map(|c| &c[..4]);

        // Some of the features keep their colors: they may differ from the given ones
        self.varied_colors = (kept && !given.is_empty()) || colors.iter().any(|c| Some(&c[..4]) != first);

        self.translucent_style = translucent || (kept && self.translucent_style);

        let largest = largest_sizes(given);

        self.largest_sizes = if kept { largest.max(self.largest_sizes) } else { largest };
        // The alphas of its color and of its second color
        for (feature_translucent, feature_style) in self.translucent.iter_mut().zip(given.as_chunks::<FLOATS>().0) {
            *feature_translucent = feature_style[3] < 1.0 || feature_style[7] < 1.0;
        }
        for (key, feature_style) in self.color_keys.iter_mut().zip(given.as_chunks::<FLOATS>().0) {
            *key = feature_style[..8]
                .iter()
                .fold(0u64, |key, c| key.rotate_left(8) ^ u64::from(c.to_bits()));
        }

        gpu.write_table(&self.styles, bytemuck::cast_slice(&self.layout.pack(given)));
    }

    /// The most the two sizes of a feature add up to, at any zoom (a circle's radius and its stroke's width), of the
    /// styles given by `set_style`
    #[must_use]
    pub fn largest_sizes(&self) -> f32 {
        self.largest_sizes
    }

    /// The texels of every feature (a vector tile's, packed by `renderer::feature_texels` in its
    /// layout), its color the first of a feature's, its second color the last; ignored if they are not those of its
    /// features
    pub fn set_texels(&mut self, gpu: &dyn Gpu, texels: &[[f32; 4]]) {
        self.version.set(self.version.get().wrapping_add(1));

        let per = self.layout.texels();

        if texels.len() != self.count * per {
            return;
        }

        let first = texels.first().copied();

        (self.varied_colors, self.translucent_style) = (false, false);
        // Each feature's colors read once: whether they differ, are translucent, and their key
        for ((feature, translucent), key) in texels
            .chunks_exact(per)
            .zip(self.translucent.iter_mut())
            .zip(self.color_keys.iter_mut())
        {
            let (color, second) = (feature[0], feature[per - 1]);

            self.varied_colors |= Some(color) != first;
            self.translucent_style |= color[3] < 1.0;
            *translucent = color[3] < 1.0 || second[3] < 1.0;
            *key = color
                .iter()
                .chain(&second)
                .fold(0u64, |key, c| key.rotate_left(8) ^ u64::from(c.to_bits()));
        }

        gpu.write_table(&self.styles, bytemuck::cast_slice(texels));
    }

    /// One value per feature; from `NO_VALUE` up (or NaN), the feature keeps its own color
    pub fn set_values(&self, gpu: &dyn Gpu, values: &[f32]) {
        self.version.set(self.version.get().wrapping_add(1));

        let n = values.len().min(self.count);

        gpu.write_table(&self.values, bytemuck::cast_slice(&clean_values(&values[..n])));
    }

    /// One byte per feature: 0 hides it
    pub fn set_mask(&self, gpu: &dyn Gpu, mask: &[u8]) {
        self.version.set(self.version.get().wrapping_add(1));

        let n = mask.len().min(self.count);

        gpu.write_table(&self.mask, &mask[..n]);
    }

    /// Colors of the values from `min` to `max`: 256 RGBA texels; None: features keep their own colors
    pub fn set_ramp(&mut self, gpu: &dyn Gpu, ramp: Option<(&[u8], f32, f32)>) {
        self.version.set(self.version.get().wrapping_add(1));

        self.ramp_range = ramp.map(|(_, min, max)| (min, max));

        let Some((rgba, _, _)) = ramp else {
            return;
        };

        if rgba.len() < RAMP_TEXELS * 4 {
            self.ramp_range = None;

            return;
        }

        self.translucent_ramp = ramp_translucent(&rgba[..RAMP_TEXELS * 4]);
        gpu.write_table(&self.ramp, &rgba[..RAMP_TEXELS * 4]);
    }

    /// How many times its tables were written (styles, values, visibility, ramp): what is drawn from them into a page
    /// of the ground is drawn again when it changes (`ground_pages::PageContent`)
    #[must_use]
    pub fn version(&self) -> u64 {
        self.version.get()
    }

    /// What it is drawn as at `zoom`, in a number: its tables as last written and its layer-wide style there. What is
    /// drawn from it into a page of the ground is drawn again when the number changes
    #[must_use]
    pub fn drawn_as(&self, zoom: f64) -> u64 {
        use std::hash::{Hash, Hasher};

        let uniforms = FeatureUniforms::new(zoom, 1.0, &self.layer, self.ramp_range, false);
        let mut state = std::collections::hash_map::DefaultHasher::new();

        (self.version(), bytemuck::bytes_of(&uniforms)).hash(&mut state);

        state.finish()
    }

    /// Whether the features' colors differ, one from another or through the ramp of their values
    #[must_use]
    pub fn varied_colors(&self) -> bool {
        self.varied_colors || self.ramp_range.is_some()
    }

    /// Whether a feature's color, or the ramp in use, has an alpha under 1: what is drawn may then show through
    /// itself where it overlaps (the joins of a line), as with a layer opacity under 1
    #[must_use]
    pub fn colors_translucent(&self) -> bool {
        self.translucent_style || (self.ramp_range.is_some() && self.translucent_ramp)
    }

    /// Whether the colors of the features `first..end` (a sublayer's of a vector tile) differ one from another, or
    /// through the ramp of their values
    #[must_use]
    pub fn colors_vary_in(&self, (first, end): (u32, u32)) -> bool {
        let end = (end as usize).min(self.color_keys.len());
        let first = (first as usize).min(end);

        self.ramp_range.is_some() || self.color_keys[first..end].windows(2).any(|w| w[0] != w[1])
    }

    /// Whether a color of the features `first..end` (a sublayer's of a vector tile), at either end of the zooms, or the
    /// ramp in use has an alpha under 1: per sublayer, as one translucent fill of a style sent every line sublayer of
    /// the tiles through the stencil
    #[must_use]
    pub fn zoom_colors_translucent_in(&self, (first, end): (u32, u32)) -> bool {
        let end = (end as usize).min(self.translucent.len());
        let first = (first as usize).min(end);

        (self.ramp_range.is_some() && self.translucent_ramp) || self.translucent[first..end].contains(&true)
    }

    /// Its tables, for a group of another layout (a vector tile's): styles, values, mask, ramp
    #[must_use]
    pub fn tables(&self) -> [&Table; 4] {
        [&self.styles, &self.values, &self.mask, &self.ramp]
    }

    /// Its group (2), described: its uniforms, then its styles, values, visibility and ramp
    #[must_use]
    pub fn bindings(&self) -> Group<'_> {
        Group::new(&self.uniforms, &self.tables().map(|table| Some(table.object())))
    }

    /// GPU memory of its tables and uniforms (bytes)
    #[must_use]
    pub fn bytes(&self) -> usize {
        let tables: usize = self.tables().into_iter().map(Table::bytes).sum();

        tables + self.uniforms.size() as usize
    }

    /// Whether the layer draws translucent: its opacity or its colors (`colors_translucent`)
    #[must_use]
    pub fn translucent(&self) -> bool {
        self.layer.translucent() || self.colors_translucent()
    }

    /// Writes the layer's uniforms for a frame at this zoom and pixel ratio
    pub fn prepare(&self, gpu: &dyn Gpu, zoom: f64, pixel_ratio: f64) {
        let uniforms = FeatureUniforms::new(zoom, pixel_ratio, &self.layer, self.ramp_range, false);

        gpu.write(&self.uniforms, 0, bytemuck::bytes_of(&uniforms));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    }

    #[test]
    fn translucent_colors_are_noticed() {
        let mut style = default_style(3);

        assert!(!style_translucent(&style, 3));
        // The second color (a stroke) counts apart
        style[FLOATS + 7] = 0.5;
        assert!(!style_translucent(&style, 3));
        assert!(style_translucent(&style, 7));
        style[2 * FLOATS + 3] = 0.99;
        assert!(style_translucent(&style, 3));

        let mut ramp = vec![255u8; RAMP_TEXELS * 4];

        assert!(!ramp_translucent(&ramp));
        ramp[RAMP_TEXELS * 4 - 1] = 128;
        assert!(ramp_translucent(&ramp));
    }

    #[test]
    fn values_not_numbers_keep_the_features_color() {
        assert_eq!(
            clean_values(&[1.0, f32::NAN, 1e30, -2.0]),
            [1.0, NO_VALUE, NO_VALUE, -2.0]
        );
    }
}
