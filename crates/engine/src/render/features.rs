//! What the feature layers (lines, circles, fills) share: the style of each feature in textures, read by their
//! shaders, so that restyling, recoloring or filtering thousands of features is one texture upload and never touches
//! the geometry.
//!
//! - The style texture holds the RGBA32F texels of each feature's style its layer needs (`Layout`): its color, two
//!   sizes given as zoom stops (up to four zoom-value pairs each, linear in between, as `MapLibre`'s
//!   `interpolate linear zoom`), its second color: a line's color and width, a circle's colors, radius and stroke
//!   width, a block's color, height and base height, a fill's color.
//! - A value per feature (R32F), turned into a color by the layer's ramp when it has one: water depth, a gauge's
//!   level… Values from 1e29 up (or NaN) keep the feature's own color.
//! - A visibility mask (R8): the filter.
//!
//! Layer-wide: an opacity given as zoom stops (a layer fading in past a zoom), and a zoom range.
//!
//! The three layers, one submodule each:
//! - `lines`: polylines with round caps and joins, dashes (rivers, outlines, routes);
//! - `circles`: points drawn as discs with a stroke (gauges, stations);
//! - `fills`: polygons, holes included, lying on the relief as shadow volumes.

mod bindings;
pub(crate) mod circles;
pub(crate) mod fills;
pub(crate) mod lines;

use crate::engine::Engine;
use crate::render::extrusions::ExtrusionLayer;
use crate::render::gl::{self, Objects, RAMP_TEXELS as RAMP, unit};
use crate::render::vectors::VectorLayer;
use circles::CircleLayer;
use fills::FillLayer;
use glow::HasContext;
use lines::LineLayer;

pub use geo::style::{FLOATS, LayerStyle, Layout, NO_VALUE, stops, stops_of};
use geo::style::{default_style, ramp_translucent, style_translucent};

/// GLSL of the feature styles for a layout (after `gl::common`): `feature_visible`, `feature_color` (the second color
/// only if the layout keeps it), `feature_size` (sizes 0 and 1, as given), `ramp_color`, `style_texel` and
/// `layer_opacity`
#[must_use]
pub fn glsl(layout: Layout) -> String {
    format!("const uint STYLE_TEXELS = {}u;\n{FEATURES}", layout.texels())
}

/// GLSL of a feature's pattern in a fragment shader (the vector tiles' fills and blocks, before their own): the icon
/// atlas (premultiplied), the pattern's place there and image pixels per CSS pixel (0: none), and the pattern at a place
/// given in CSS pixels of the world at the whole zoom under the camera's (`xy`) and at the next (`zw`)
pub(crate) const PATTERN: &str = r"
uniform highp sampler2D u_atlas;
uniform float u_zoom_fraction;
flat in vec4 v_pattern;
flat in float v_pattern_ratio;

// The pattern's pixel at a place (CSS pixels of the world at a whole zoom), repeated
vec4 pattern_at(vec2 at) {
  vec2 texel = mod(at * v_pattern_ratio, v_pattern.zw);
  return texelFetch(u_atlas, ivec2(v_pattern.xy + texel), 0);
}

// As MapLibre: the pattern of the whole zoom under the camera's fading into the next's, twice as fine, over the zoom
// between (the same size at both ends); straight alpha
vec4 pattern_faded(vec4 at) {
  vec4 c = mix(pattern_at(at.xy), pattern_at(at.zw), u_zoom_fraction);
  return vec4(c.rgb / max(c.a, 1e-4), c.a);
}
";

/// GLSL of a place for the patterns (the vector tiles' fills and blocks, vertex and fragment shaders): an offset `d`
/// (Mercator) from where `origin` is, in CSS pixels of the world at the whole zoom under the camera's (`xy`) and at the
/// next (`zw`), as `PATTERN` reads them
pub(crate) const PATTERN_PLACE: &str = r"
uniform float u_pattern_zoom;

// CSS pixels of the world per Mercator unit at the whole zoom under the camera's
float pattern_world() { return 512.0 * exp2(u_pattern_zoom); }

vec4 pattern_place(vec2 d, vec4 origin) {
  float world = pattern_world();
  return vec4(d * world, d * world * 2.0) + origin;
}
";

/// GLSL of the feature styles, after `STYLE_TEXELS` (`glsl`)
const FEATURES: &str = r"
uniform highp sampler2D u_style;
uniform highp sampler2D u_values;
uniform highp sampler2D u_mask;
uniform sampler2D u_ramp;
// Ramp: lowest and highest value, 1 when the layer has one
uniform vec3 u_ramp_range;
uniform float u_zoom;
uniform float u_pixel_ratio;
uniform vec4 u_opacity_zooms;
uniform vec4 u_opacity_values;
// The color follows the zoom: from the first color at the first zoom of the first size to the second color at its
// last (the vector tiles' features, styled at the zooms their tile is drawn over); at its second when its zooms span
// more than a level and a half (a tile of the source's deepest level, styled from half a level under it to six
// over it: its colors at the zooms the street-level views see, not smeared over six levels)
uniform bool u_zoom_colors;

vec4 style_texel(uint f, uint k) { return texelFetch(u_style, table_texel(f * STYLE_TEXELS + k), 0); }

// Linear between up to four (zoom, value) stops, constant outside
float stops(vec4 z, vec4 v) {
  if (u_zoom <= z.x) return v.x;
  if (u_zoom <= z.y) return mix(v.x, v.y, (u_zoom - z.x) / max(z.y - z.x, 1e-6));
  if (u_zoom <= z.z) return mix(v.y, v.z, (u_zoom - z.y) / max(z.z - z.y, 1e-6));
  if (u_zoom <= z.w) return mix(v.z, v.w, (u_zoom - z.z) / max(z.w - z.z, 1e-6));
  return v.w;
}

bool feature_visible(uint f) {
  if (texelFetch(u_mask, table_texel(f), 0).r <= 0.5) return false;
  // A vector tile's feature: its zoom range (its filter at each zoom), none if empty
  if (STYLE_TEXELS == 7u) {
    vec4 range = style_texel(f, 5u);
    if (range.y > range.x && (u_zoom < range.x || u_zoom >= range.y)) return false;
  }
  return true;
}

// The color of value `v` through the layer's ramp, with the alpha of `c`; `c` without a ramp or a value
vec4 ramp_color(vec4 c, float v) {
  if (u_ramp_range.z > 0.5 && v < 1e29 && v == v) {
    float t = clamp((v - u_ramp_range.x) / max(u_ramp_range.y - u_ramp_range.x, 1e-30), 0.0, 1.0);
    vec4 r = texture(u_ramp, ramp_uv(t));
    c = vec4(r.rgb, r.a * c.a);
  }
  return c;
}

// Its color (k = 0), through the ramp by its value; its second color (k = 1), the last texel of its style
vec4 feature_color(uint f, uint k) {
  if (k > 0u) return style_texel(f, STYLE_TEXELS - 1u);
  vec4 c = style_texel(f, 0u);
  if (u_zoom_colors) {
    vec4 z = style_texel(f, 1u);
    float end = z.w - z.x > 1.5 ? z.y : z.w;
    c = mix(c, style_texel(f, STYLE_TEXELS - 1u), clamp((u_zoom - z.x) / max(end - z.x, 1e-6), 0.0, 1.0));
  }
  return u_ramp_range.z > 0.5 ? ramp_color(c, texelFetch(u_values, table_texel(f), 0).r) : c;
}

float feature_size(uint f, uint k) { return stops(style_texel(f, 1u + 2u * k), style_texel(f, 2u + 2u * k)); }

float layer_opacity() { return stops(u_opacity_zooms, u_opacity_values); }
";

/// The feature textures of a layer
pub struct Features {
    /// Number of features, the size of each per-feature table
    pub count: usize,
    layout: Layout,
    style: glow::Texture,
    values: glow::Texture,
    mask: glow::Texture,
    ramp: glow::Texture,
    ramp_range: Option<(f32, f32)>,
    /// A feature's color or the ramp has an alpha under 1 (`colors_translucent`)
    translucent_style: bool,
    translucent_ramp: bool,
    /// Per feature: its color or its second color (the one it moves to with the zoom, `zoom_colors`: opaque at a
    /// tile's first zoom, maybe translucent at its last) has an alpha under 1 (`zoom_colors_translucent_in`)
    translucent: Vec<bool>,
    /// The layer-wide style (opacity stops, zoom range, visibility)
    pub layer: LayerStyle,
}

gl::uniform_struct! {
    /// Uniform locations of `FEATURES`
    pub struct FeatureUniforms {
        style: "u_style",
        values: "u_values",
        mask: "u_mask",
        ramp: "u_ramp",
        ramp_range: "u_ramp_range",
        zoom: "u_zoom",
        opacity_zooms: "u_opacity_zooms",
        opacity_values: "u_opacity_values",
        pixel_ratio: "u_pixel_ratio",
        zoom_colors: "u_zoom_colors",
    }
}

impl FeatureUniforms {
    /// Looks the uniforms up in `program` (one that includes `FEATURES`) and sets its sampler units
    pub fn new(gl: &glow::Context, program: glow::Program) -> Self {
        let uniforms = Self::locate(gl, program);

        gl::sampler_units(
            gl,
            program,
            &[
                (uniforms.style.as_ref(), unit::STYLE),
                (uniforms.values.as_ref(), unit::VALUES),
                (uniforms.mask.as_ref(), unit::MASK),
                (uniforms.ramp.as_ref(), unit::RAMP),
            ],
        );

        uniforms
    }

    /// Makes the colors follow the zoom (`u_zoom_colors`, off unless set: the vector tiles' features), program in use
    pub fn zoom_colors(&self, gl: &glow::Context, on: bool) {
        // SAFETY: a uniform of the program in use
        unsafe { gl.uniform_1_i32(self.zoom_colors.as_ref(), i32::from(on)) };
    }
}

impl Features {
    /// Textures for `count` features styled as `layout` says: black, size 1, visible, no value
    pub fn new(gl: &glow::Context, count: usize, layout: Layout) -> Result<Self, String> {
        // Everything created is deleted again if a step fails
        let mut objects = Objects::new(gl);
        let style = objects.adopt_texture(gl::table_texture(
            gl,
            glow::RGBA32F,
            count.saturating_mul(layout.texels()),
        )?);
        let values = objects.adopt_texture(gl::table_texture(gl, glow::R32F, count)?);
        let mask = objects.adopt_texture(gl::table_texture(gl, glow::R8, count)?);
        let ramp = objects.texture()?;

        ramp_storage(gl, ramp);
        objects.keep();

        let mut features = Self {
            count,
            layout,
            style,
            values,
            mask,
            ramp,
            ramp_range: None,
            translucent_style: false,
            translucent_ramp: false,
            translucent: vec![false; count],
            layer: LayerStyle::default(),
        };

        features.set_style(gl, &default_style(count));
        features.set_values(gl, &vec![NO_VALUE; count]);
        features.set_mask(gl, &vec![255u8; count]);

        Ok(features)
    }

    /// `FLOATS` per feature: color (RGBA 0-1), second color, then two sizes as stops: four zooms, four values each.
    /// What the layout keeps of it is uploaded
    pub fn set_style(&mut self, gl: &glow::Context, style: &[f32]) {
        let n = (style.len() / FLOATS).min(self.count) * FLOATS;
        // The features past the style given keep theirs, and whether one of them was translucent
        let translucent = style_translucent(&style[..n], 3);
        let kept = n < self.count * FLOATS;

        self.translucent_style = translucent || (kept && self.translucent_style);
        for (t, s) in self.translucent.iter_mut().zip(style[..n].as_chunks::<FLOATS>().0) {
            *t = s[3] < 1.0 || s[7] < 1.0;
        }

        let packed = self.layout.pack(&style[..n]);

        gl::upload_into(gl, self.style, glow::RGBA32F, gl::bytes(&packed), packed.len() / 4);
    }

    /// One value per feature; from `NO_VALUE` up (or NaN), the feature keeps its own color
    pub fn set_values(&self, gl: &glow::Context, values: &[f32]) {
        let n = values.len().min(self.count);
        let clean = geo::style::clean_values(&values[..n]);

        gl::upload_into(gl, self.values, glow::R32F, gl::bytes(&clean), n);
    }

    /// One byte per feature: 0 hides it
    pub fn set_mask(&self, gl: &glow::Context, mask: &[u8]) {
        let n = mask.len().min(self.count);

        gl::upload_into(gl, self.mask, glow::R8, &mask[..n], n);
    }

    /// Colors of the values from `min` to `max`: 256 RGBA texels; None: features keep their own colors
    pub fn set_ramp(&mut self, gl: &glow::Context, ramp: Option<(&[u8], f32, f32)>) {
        self.ramp_range = ramp.map(|(_, min, max)| (min, max));

        let Some((rgba, _, _)) = ramp else {
            return;
        };

        if rgba.len() < RAMP * 4 {
            self.ramp_range = None;

            return;
        }
        self.translucent_ramp = ramp_translucent(&rgba[..RAMP * 4]);

        // SAFETY: upload of the whole ramp texture
        unsafe {
            gl.bind_texture(glow::TEXTURE_2D, Some(self.ramp));
            gl.tex_sub_image_2d(
                glow::TEXTURE_2D,
                0,
                0,
                0,
                RAMP as i32,
                1,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(Some(&rgba[..RAMP * 4])),
            );
        }
    }

    /// Whether a feature's color, or the ramp in use, has an alpha under 1: what is drawn may then show through
    /// itself where it overlaps (the joins of a line), as with a layer opacity under 1
    #[must_use]
    pub fn colors_translucent(&self) -> bool {
        self.translucent_style || (self.ramp_range.is_some() && self.translucent_ramp)
    }

    /// Whether a color of the features `first..end` (a sublayer's of a vector tile), at either end of the zooms, or the
    /// ramp in use has an alpha under 1: per sublayer, as one translucent fill of a style sent every line sublayer of
    /// the tiles to the stencil
    #[must_use]
    pub fn zoom_colors_translucent_in(&self, (first, end): (u32, u32)) -> bool {
        let end = (end as usize).min(self.translucent.len());
        let first = (first as usize).min(end);

        (self.ramp_range.is_some() && self.translucent_ramp) || self.translucent[first..end].contains(&true)
    }

    /// Whether the layer draws translucent: its opacity or its colors (`colors_translucent`)
    #[must_use]
    pub fn translucent(&self) -> bool {
        self.layer.translucent() || self.colors_translucent()
    }

    /// Binds the textures and sets the uniforms of `FEATURES` (program in use)
    pub fn bind(&self, gl: &glow::Context, uniforms: &FeatureUniforms, zoom: f64, pixel_ratio: f64) {
        self.bind_textures(gl, true);
        Self::set_uniforms(gl, uniforms, zoom, pixel_ratio, &self.layer, self.ramp_range);
    }

    /// Binds the feature textures (program in use): the styles and the visibility, and with `values` the values and
    /// their ramp (left out for features colored without a ramp: the shader does not read them)
    pub fn bind_textures(&self, gl: &glow::Context, values: bool) {
        let all = [
            (unit::STYLE, self.style),
            (unit::MASK, self.mask),
            (unit::VALUES, self.values),
            (unit::RAMP, self.ramp),
        ];

        // SAFETY: bindings on the program in use (its sampler units set once, by `FeatureUniforms::new`)
        unsafe {
            for &(unit, texture) in &all[..if values { 4 } else { 2 }] {
                gl.active_texture(glow::TEXTURE0 + unit);
                gl.bind_texture(glow::TEXTURE_2D, Some(texture));
            }
            gl.active_texture(glow::TEXTURE0);
        }
    }

    /// Sets the uniforms of `FEATURES` that do not depend on the features (program in use): the camera's zoom and pixel
    /// ratio, a layer-wide style (the features' own, or a sublayer's of vector tiles), the range of the ramp (None:
    /// colors without a ramp). Once for the tiles of a sublayer, whose features differ but not these
    pub fn set_uniforms(
        gl: &glow::Context,
        uniforms: &FeatureUniforms,
        zoom: f64,
        pixel_ratio: f64,
        layer: &LayerStyle,
        ramp_range: Option<(f32, f32)>,
    ) {
        let FeatureUniforms {
            ramp_range: range,
            zoom: zoom_u,
            opacity_zooms,
            opacity_values,
            pixel_ratio: ratio,
            ..
        } = uniforms;
        let (lo, hi, on) = ramp_range.map_or((0.0, 1.0, 0.0), |(lo, hi)| (lo, hi, 1.0));

        // SAFETY: uniforms on the program in use
        unsafe {
            gl.uniform_3_f32(range.as_ref(), lo, hi, on);
            gl.uniform_1_f32(zoom_u.as_ref(), zoom as f32);
            gl.uniform_4_f32_slice(opacity_zooms.as_ref(), &layer.opacity[0]);
            gl.uniform_4_f32_slice(opacity_values.as_ref(), &layer.opacity[1]);
            gl.uniform_1_f32(ratio.as_ref(), pixel_ratio as f32);
        }
    }

    /// Deletes the four textures; the features are not used afterwards
    pub fn delete(&self, gl: &glow::Context) {
        // SAFETY: textures owned by this layer, not used afterwards
        unsafe {
            for texture in [self.style, self.values, self.mask, self.ramp] {
                gl.delete_texture(texture);
            }
        }
    }
}

/// A texture of two floats per entry (RG32F), read with `table_texel`: the feature of each line and its length,
/// exact up to 2^24 features
pub fn index_texture(gl: &glow::Context, entries: &[f32]) -> Result<glow::Texture, String> {
    let texture = gl::table_texture(gl, glow::RG32F, entries.len() / 2)?;

    gl::upload_into(gl, texture, glow::RG32F, gl::bytes(entries), entries.len() / 2);

    Ok(texture)
}

impl Engine {
    /// Runs `f` on the feature textures of a line, circle or fill layer, or of the batch `key` of an extrusion layer
    /// or of the tile `key` of a vector tile layer (all its batches or tiles without a key)
    fn with_features(&mut self, id: u32, key: Option<u32>, mut f: impl FnMut(&mut Features, &glow::Context)) {
        if let Some((l, gl)) = self.layer_mut::<LineLayer>(id) {
            f(&mut l.features, gl);
        } else if let Some((l, gl)) = self.layer_mut::<CircleLayer>(id) {
            f(&mut l.features, gl);
        } else if let Some((l, gl)) = self.layer_mut::<FillLayer>(id) {
            f(&mut l.features, gl);
        } else if let Some((l, gl)) = self.layer_mut::<ExtrusionLayer>(id) {
            for features in l.features(key) {
                f(features, gl);
            }
        } else if let Some((l, gl)) = self.layer_mut::<VectorLayer>(id) {
            for features in l.features(key) {
                f(features, gl);
            }
        }
    }
}

/// The storage of a ramp texture just created: `RAMP` RGBA8 texels in a row, linear, clamped (left bound to
/// `TEXTURE_2D`); the feature layers' and the network layer's
pub(crate) fn ramp_storage(gl: &glow::Context, ramp: glow::Texture) {
    // SAFETY: storage and parameters of a texture just created on a live context
    unsafe {
        gl.bind_texture(glow::TEXTURE_2D, Some(ramp));
        gl.tex_storage_2d(glow::TEXTURE_2D, 1, glow::RGBA8, RAMP as i32, 1);
        for (key, value) in [
            (glow::TEXTURE_MIN_FILTER, glow::LINEAR),
            (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
            (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
            (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
        ] {
            gl.tex_parameter_i32(glow::TEXTURE_2D, key, value as i32);
        }
    }
}
