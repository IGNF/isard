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
use crate::render::layers::extrusions::ExtrusionLayer;
use crate::render::layers::vectors::VectorLayer;
use crate::render::shared::table;
use isard_core::draw::gpu::Gpu;
#[cfg(target_arch = "wasm32")]
use isard_core::style::RAMP_TEXELS as RAMP;
pub use isard_scene::features::Features;

/// A ramp: `RAMP_TEXELS` RGBA8 texels, read linearly (the point clouds')
#[cfg(target_arch = "wasm32")]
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
