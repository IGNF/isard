//! What the feature layers (lines, circles, fills) share: the style of each feature in tables, read by their shaders,
//! so that restyling, recoloring or filtering thousands of features is one texture write and never touches the
//! geometry (`isard_core::style` says what the tables hold).
//!
//! - The styles: the RGBA32F texels of each feature's style its layer needs (`Layout`).
//! - A value per feature (R32F), turned into a color by the layer's ramp when it has one; from `NO_VALUE` up (or NaN)
//!   the feature keeps its own color.
//! - A visibility mask (R8): the filter.
//!
//! Layer-wide, in a uniform: an opacity given as zoom stops, the zoom, the ramp's range.
//!
//! The three layers, one submodule each:
//! - `lines`: polylines with round caps and joins, dashes (rivers, outlines, routes);
//! - `circles`: points drawn as discs with a stroke (gauges, stations);
//! - `fills`: polygons, holes included, lying on the relief as shadow volumes.

mod bindings;
pub mod circles;
pub mod fills;
pub mod lines;
#[cfg(not(feature = "webgl"))]
pub mod parts;
pub mod volumes;

use crate::engine::Engine;
use crate::render::Shared;
use crate::render::draw::memory::GroupKey;
use crate::render::layers::extrusions::ExtrusionLayer;
use crate::render::layers::vectors::VectorLayer;
use crate::render::shared::table;
use isard_core::draw::gpu::{Buffer, Freed, Gpu, Table, TableFormat};
use isard_core::style::{FLOATS, LayerStyle, Layout, NO_VALUE, RAMP_TEXELS as RAMP};

/// WGSL of the feature styles for a layout (after `view.wgsl`): `table_texel`, `feature_visible`, `feature_color`
/// (the second color only if the layout keeps it), `feature_size` (sizes 0 and 1, as given), `ramp_color`,
/// `style_texel`, `layer_opacity`, `zoom` and `pixel_ratio`
#[must_use]
pub fn wgsl(layout: Layout) -> String {
    format!(
        "const STYLE_TEXELS: u32 = {}u;\n{}{}",
        layout.texels(),
        table::WGSL,
        include_str!("features/features.wgsl")
    )
}

/// A ramp: `RAMP_TEXELS` RGBA8 texels, read linearly
pub fn ramp_texture(device: &wgpu::Device, label: &str) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: RAMP as u32,
            height: 1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    })
}

/// The layout of the features' group (2): the layer's uniforms, the styles, values, mask, the ramp and its sampler.
/// `tile`: a vector tile's, its uniforms a sublayer's (a dynamic offset into the layer's) and its line table after
pub fn bind_group_layout(device: &wgpu::Device, tile: bool) -> wgpu::BindGroupLayout {
    let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
        ty,
        count: None,
    };

    let mut entries = vec![
        entry(
            0,
            wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: tile,
                min_binding_size: None,
            },
        ),
        table::layout_entry(1),
        table::layout_entry(2),
        table::layout_entry(3),
        entry(
            4,
            wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
        ),
        entry(5, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)),
    ];

    if tile {
        entries.push(table::layout_entry(6));
    }

    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some(if tile { "tile features" } else { "features" }),
        entries: &entries,
    })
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

/// The feature tables of a layer and its uniforms, by handle (`isard_core::draw::gpu`); their group made by the backend
/// (`group`)
pub struct Features {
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
    /// Per feature: its color or its second color (the one it moves to with the zoom, a vector tile's: opaque at a
    /// tile's first zoom, maybe translucent at its last) has an alpha under 1 (`zoom_colors_translucent_in`)
    translucent: Vec<bool>,
    /// Per feature, its two colors' bits folded into one number: whether a run of features' colors differ
    /// (`colors_vary_in`)
    color_keys: Vec<u64>,
    /// The features' colors differ (one from another, or a value through the ramp): a fill over the relief finds each
    /// pixel's feature (`fills.rs`) rather than color it from any prism's face
    varied_colors: bool,
    /// The layer-wide style (opacity stops, zoom range, visibility)
    pub layer: LayerStyle,
}

impl Features {
    /// Tables for `count` features styled as `layout` says: black, size 1, visible, no value
    ///
    /// # Errors
    ///
    /// When a table needs more rows than the GPU's largest texture
    pub fn new(gpu: &dyn Gpu, count: usize, layout: Layout) -> Result<Self, String> {
        let styles = gpu.table(TableFormat::Rgba32Float, count.saturating_mul(layout.texels()))?;
        let values = gpu.table(TableFormat::R32Float, count)?;
        let mask = gpu.table(TableFormat::R8, count)?;
        let ramp = gpu.table(TableFormat::Rgba8, RAMP)?;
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
            translucent: vec![false; count],
            color_keys: vec![0; count],
            varied_colors: false,
            layer: LayerStyle::default(),
        };

        features.set_style(gpu, &isard_core::style::default_style(count));
        features.set_values(gpu, &vec![NO_VALUE; count]);
        features.set_mask(gpu, &vec![255u8; count]);

        Ok(features)
    }

    /// `FLOATS` per feature: color (RGBA 0-1), second color, then two sizes as stops: four zooms, four values each.
    /// What the layout keeps of it is written
    pub fn set_style(&mut self, gpu: &dyn Gpu, style: &[f32]) {
        let given = &style[..(style.len() / FLOATS).min(self.count) * FLOATS];
        // The features past the style given keep theirs, and whether one of them was translucent
        let translucent = isard_core::style::style_translucent(given, 3);
        let kept = given.len() < self.count * FLOATS;
        let colors = given.as_chunks::<FLOATS>().0;
        let first = colors.first().map(|c| &c[..4]);

        // Some of the features keep their colors: they may differ from the given ones
        self.varied_colors = (kept && !given.is_empty()) || colors.iter().any(|c| Some(&c[..4]) != first);

        self.translucent_style = translucent || (kept && self.translucent_style);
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

    /// One value per feature; from `NO_VALUE` up (or NaN), the feature keeps its own color
    pub fn set_values(&self, gpu: &dyn Gpu, values: &[f32]) {
        let n = values.len().min(self.count);

        gpu.write_table(
            &self.values,
            bytemuck::cast_slice(&isard_core::style::clean_values(&values[..n])),
        );
    }

    /// One byte per feature: 0 hides it
    pub fn set_mask(&self, gpu: &dyn Gpu, mask: &[u8]) {
        let n = mask.len().min(self.count);

        gpu.write_table(&self.mask, &mask[..n]);
    }

    /// Colors of the values from `min` to `max`: 256 RGBA texels; None: features keep their own colors
    pub fn set_ramp(&mut self, gpu: &dyn Gpu, ramp: Option<(&[u8], f32, f32)>) {
        self.ramp_range = ramp.map(|(_, min, max)| (min, max));

        let Some((rgba, _, _)) = ramp else {
            return;
        };

        if rgba.len() < RAMP * 4 {
            self.ramp_range = None;

            return;
        }

        self.translucent_ramp = isard_core::style::ramp_translucent(&rgba[..RAMP * 4]);
        gpu.write_table(&self.ramp, &rgba[..RAMP * 4]);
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

    /// The group (2) the layer's pipelines read them from: its uniforms, tables and the ramp's sampler, made by the
    /// backend the first time and kept while they are
    #[must_use]
    pub fn group(&self, shared: &Shared) -> wgpu::BindGroup {
        let key = GroupKey {
            kind: "features",
            binds: [
                Some(Freed::Buffer(self.uniforms.id())),
                Some(Freed::Table(self.styles.id())),
                Some(Freed::Table(self.values.id())),
                Some(Freed::Table(self.mask.id())),
            ],
        };

        shared.memory.group(key, |objects| {
            let [styles, values, mask, ramp] = self.tables().map(|t| objects.table(t));

            shared.memory.device().create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("features"),
                layout: &shared.features_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: objects.buffer(&self.uniforms).as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(styles),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(values),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(mask),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: wgpu::BindingResource::TextureView(ramp),
                    },
                    wgpu::BindGroupEntry {
                        binding: 5,
                        resource: wgpu::BindingResource::Sampler(&shared.linear),
                    },
                ],
            })
        })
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

impl Engine {
    /// Runs `f` on the feature tables of a line, circle or fill layer, or of the batch `key` of an extrusion layer or of
    /// the tile `key` of a vector tile layer (all its batches or tiles without a key)
    fn with_features(&mut self, id: u32, key: Option<u32>, mut f: impl FnMut(&mut Features, &dyn Gpu)) {
        let shared = self.shared.clone();
        let gpu: &dyn Gpu = &shared.memory;

        if let Some(layer) = self.layer_mut::<lines::LineLayer>(id) {
            f(&mut layer.features, gpu);
        } else if let Some(layer) = self.layer_mut::<circles::CircleLayer>(id) {
            f(&mut layer.features, gpu);
        } else if let Some(layer) = self.layer_mut::<fills::FillLayer>(id) {
            f(&mut layer.features, gpu);
        } else if let Some(layer) = self.layer_mut::<volumes::VolumeLayer>(id) {
            f(&mut layer.features, gpu);
        } else if let Some(layer) = self.layer_mut::<ExtrusionLayer>(id) {
            for features in layer.features(key) {
                f(features, gpu);
            }
        } else if let Some(layer) = self.layer_mut::<VectorLayer>(id) {
            for features in layer.features(key) {
                f(features, gpu);
            }
        }
    }
}
