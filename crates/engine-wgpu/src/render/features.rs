//! What the feature layers (lines, circles, fills) share: the style of each feature in tables, read by their shaders,
//! so that restyling, recoloring or filtering thousands of features is one texture write and never touches the
//! geometry (`geo::style` says what the tables hold).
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

use crate::engine::Engine;
use crate::render::table;
use geo::style::{FLOATS, LayerStyle, Layout, NO_VALUE, RAMP_TEXELS as RAMP};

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

/// The layout of the features' group (2): the layer's uniforms, the styles, values, mask, the ramp and its sampler
pub fn bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
        ty,
        count: None,
    };

    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("features"),
        entries: &[
            entry(
                0,
                wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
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
        ],
    })
}

/// The ramps' sampler: linear, clamped
pub fn ramp_sampler(device: &wgpu::Device) -> wgpu::Sampler {
    device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("ramp"),
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    })
}

/// The layer's uniforms, as `features.wgsl` reads them
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct FeatureUniforms {
    opacity_zooms: [f32; 4],
    opacity_values: [f32; 4],
    ramp: [f32; 4],
    misc: [f32; 4],
}

/// The feature tables of a layer and their group
pub struct Features {
    /// Number of features, the size of each per-feature table
    pub count: usize,
    layout: Layout,
    styles: wgpu::Texture,
    values: wgpu::Texture,
    mask: wgpu::Texture,
    ramp: wgpu::Texture,
    uniforms: wgpu::Buffer,
    /// The group (2) the layer's pipelines read them from
    pub group: wgpu::BindGroup,
    ramp_range: Option<(f32, f32)>,
    /// A feature's color or the ramp has an alpha under 1 (`colors_translucent`)
    translucent_style: bool,
    translucent_ramp: bool,
    /// The layer-wide style (opacity stops, zoom range, visibility)
    pub layer: LayerStyle,
}

impl Features {
    /// Tables for `count` features styled as `layout` says: black, size 1, visible, no value
    ///
    /// # Errors
    ///
    /// When a table needs more rows than the GPU's largest texture
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        shared: &crate::render::Shared,
        count: usize,
        layout: Layout,
    ) -> Result<Self, String> {
        let styles = table::texture(
            device,
            "feature styles",
            wgpu::TextureFormat::Rgba32Float,
            count.saturating_mul(layout.texels()),
        )?;
        let values = table::texture(device, "feature values", wgpu::TextureFormat::R32Float, count)?;
        let mask = table::texture(device, "feature mask", wgpu::TextureFormat::R8Unorm, count)?;
        let ramp = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("feature ramp"),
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
        });
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("feature layer"),
            size: size_of::<FeatureUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let view = |t: &wgpu::Texture| t.create_view(&wgpu::TextureViewDescriptor::default());
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("features"),
            layout: &shared.features_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniforms.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&view(&styles)),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&view(&values)),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&view(&mask)),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(&view(&ramp)),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::Sampler(&shared.ramp_sampler),
                },
            ],
        });
        let mut features = Self {
            count,
            layout,
            styles,
            values,
            mask,
            ramp,
            uniforms,
            group,
            ramp_range: None,
            translucent_style: false,
            translucent_ramp: false,
            layer: LayerStyle::default(),
        };

        features.set_style(queue, &geo::style::default_style(count));
        features.set_values(queue, &vec![NO_VALUE; count]);
        features.set_mask(queue, &vec![255u8; count]);

        Ok(features)
    }

    /// `FLOATS` per feature: color (RGBA 0-1), second color, then two sizes as stops: four zooms, four values each.
    /// What the layout keeps of it is written
    pub fn set_style(&mut self, queue: &wgpu::Queue, style: &[f32]) {
        let n = (style.len() / FLOATS).min(self.count) * FLOATS;
        // The features past the style given keep theirs, and whether one of them was translucent
        let translucent = geo::style::style_translucent(&style[..n], 3);
        let kept = n < self.count * FLOATS;

        self.translucent_style = translucent || (kept && self.translucent_style);
        table::write(
            queue,
            &self.styles,
            bytemuck::cast_slice(&self.layout.pack(&style[..n])),
        );
    }

    /// One value per feature; from `NO_VALUE` up (or NaN), the feature keeps its own color
    pub fn set_values(&self, queue: &wgpu::Queue, values: &[f32]) {
        let n = values.len().min(self.count);

        table::write(
            queue,
            &self.values,
            bytemuck::cast_slice(&geo::style::clean_values(&values[..n])),
        );
    }

    /// One byte per feature: 0 hides it
    pub fn set_mask(&self, queue: &wgpu::Queue, mask: &[u8]) {
        let n = mask.len().min(self.count);

        table::write(queue, &self.mask, &mask[..n]);
    }

    /// Colors of the values from `min` to `max`: 256 RGBA texels; None: features keep their own colors
    pub fn set_ramp(&mut self, queue: &wgpu::Queue, ramp: Option<(&[u8], f32, f32)>) {
        self.ramp_range = ramp.map(|(_, min, max)| (min, max));

        let Some((rgba, _, _)) = ramp else {
            return;
        };

        if rgba.len() < RAMP * 4 {
            self.ramp_range = None;

            return;
        }
        self.translucent_ramp = geo::style::ramp_translucent(&rgba[..RAMP * 4]);
        table::write(queue, &self.ramp, &rgba[..RAMP * 4]);
    }

    /// Whether a feature's color, or the ramp in use, has an alpha under 1: what is drawn may then show through
    /// itself where it overlaps (the joins of a line), as with a layer opacity under 1
    #[must_use]
    pub fn colors_translucent(&self) -> bool {
        self.translucent_style || (self.ramp_range.is_some() && self.translucent_ramp)
    }

    /// Whether the layer draws translucent: its opacity or its colors (`colors_translucent`)
    #[must_use]
    pub fn translucent(&self) -> bool {
        self.layer.translucent() || self.colors_translucent()
    }

    /// Writes the layer's uniforms for a frame at this zoom and pixel ratio
    pub fn prepare(&self, queue: &wgpu::Queue, zoom: f64, pixel_ratio: f64) {
        let (lo, hi, on) = self.ramp_range.map_or((0.0, 1.0, 0.0), |(lo, hi)| (lo, hi, 1.0));

        queue.write_buffer(
            &self.uniforms,
            0,
            bytemuck::bytes_of(&FeatureUniforms {
                opacity_zooms: self.layer.opacity[0],
                opacity_values: self.layer.opacity[1],
                ramp: [lo, hi, on, zoom as f32],
                misc: [pixel_ratio as f32, 0.0, 0.0, 0.0],
            }),
        );
    }
}

impl Engine {
    /// Runs `f` on the feature tables of a line, circle or fill layer (`key`: an extrusion's batch or a vector tile,
    /// once they are ported)
    fn with_features(&mut self, id: u32, _key: Option<u32>, f: impl FnOnce(&mut Features, &wgpu::Queue)) {
        let queue = self.gpu.queue.clone();

        if let Some(l) = self.layer_mut::<lines::LineLayer>(id) {
            f(&mut l.features, &queue);
        } else if let Some(l) = self.layer_mut::<circles::CircleLayer>(id) {
            f(&mut l.features, &queue);
        } else if let Some(l) = self.layer_mut::<fills::FillLayer>(id) {
            f(&mut l.features, &queue);
        }
    }
}
