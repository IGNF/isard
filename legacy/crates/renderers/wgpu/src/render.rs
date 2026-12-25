//! What the engine draws, each part with its pipelines and buffers

pub mod layers;
pub mod shared;

use std::rc::Rc;

/// What the layers over the ground share, made once per engine: the layouts of their groups, the textures bound where
/// there is nothing to read, their pipelines (made with the first layer of each kind)
pub struct Shared {
    /// The canvas's format, which the pipelines draw into, and the samples a pixel of the frame
    pub format: wgpu::TextureFormat,
    pub samples: u32,
    /// Half floats can be drawn into, blended and filtered
    pub float_targets: bool,
    /// The view's group (0)
    pub view_layout: wgpu::BindGroupLayout,
    /// Linear, clamped: the ramps, the atlases
    pub linear: wgpu::Sampler,
    /// An empty pool of altitudes: bound without relief
    pub empty_heights: wgpu::TextureView,
    /// An empty pool of a raster's tiles: bound without a raster draped (`draped`)
    pub empty_pool: wgpu::TextureView,
    /// wgpu's pipelines, the renderer's own (`Wgpu::shared`)
    pub backend: Rc<isard_rhi::wgpu::encode::WgpuPipelines>,
    /// Reads the images with their mipmaps (trilinear: a video's single level as well)
    pub images: wgpu::Sampler,
    /// The buffers and tables the layers hold by handle (`isard_rhi::memory`), the renderer's own (`Wgpu::shared`)
    pub memory: Rc<isard_rhi::wgpu::memory::Memory>,
}

impl Shared {
    /// For a canvas of `format` drawn with `samples` a pixel, half floats drawn into or not (`float_targets`)
    pub fn new(
        device: &wgpu::Device,
        (memory, backend): (
            Rc<isard_rhi::wgpu::memory::Memory>,
            Rc<isard_rhi::wgpu::encode::WgpuPipelines>,
        ),
        ((format, samples), float_targets): ((wgpu::TextureFormat, u32), bool),
        view_layout: &wgpu::BindGroupLayout,
    ) -> Self {
        Self {
            format,
            samples,
            float_targets,
            view_layout: view_layout.clone(),
            linear: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("linear"),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            }),
            empty_heights: layers::raster::empty(device, wgpu::TextureFormat::R32Float),
            empty_pool: layers::raster::empty(device, wgpu::TextureFormat::Rgba8Unorm),
            backend,
            images: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("images"),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::MipmapFilterMode::Linear,
                ..Default::default()
            }),
            memory,
        }
    }

    /// What the pipelines of the frame draw into: the canvas's format and the samples a pixel
    pub fn target(&self) -> (wgpu::TextureFormat, u32) {
        (self.format, self.samples)
    }

    /// The samples a pixel of a pipeline drawing into the frame, or into the picking pass (1)
    pub fn multisample(&self, pick: bool) -> wgpu::MultisampleState {
        multisample(if pick { 1 } else { self.samples })
    }

    /// A pipeline layout of these groups, after the view's
    pub fn pipeline_layout(
        &self,
        device: &wgpu::Device,
        label: &str,
        groups: &[&wgpu::BindGroupLayout],
    ) -> wgpu::PipelineLayout {
        let layouts: Vec<Option<&wgpu::BindGroupLayout>> = std::iter::once(&self.view_layout)
            .chain(groups.iter().copied())
            .map(Some)
            .collect();

        device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some(label),
            bind_group_layouts: &layouts,
            immediate_size: 0,
        })
    }
}

/// The format of the picking pass's target (`engine::pick`): a feature's number and the layer's ordinal
#[cfg(target_arch = "wasm32")]
pub const PICK_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// Drawn with `samples` a pixel (the frame's, or 1 off it)
pub fn multisample(samples: u32) -> wgpu::MultisampleState {
    wgpu::MultisampleState {
        count: samples,
        ..Default::default()
    }
}

/// The stages reading the groups of uniforms: the vertex and fragment shaders, and the compute ones (the projection
/// of the 3D Tiles' splats)
pub const UNIFORM_STAGES: wgpu::ShaderStages = wgpu::ShaderStages::VERTEX_FRAGMENT.union(wgpu::ShaderStages::COMPUTE);

/// The layout of a group of one uniform buffer (binding 0, `UNIFORM_STAGES`), of `size` bytes when given: then checked
/// against the shader once, when a pipeline is made, rather than by the browser at each draw
pub fn uniform_layout(device: &wgpu::Device, label: &str, size: Option<u64>) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some(label),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: UNIFORM_STAGES,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: size.and_then(wgpu::BufferSize::new),
            },
            count: None,
        }],
    })
}

/// The depth of a pipeline drawn in the frame's pass that neither tests nor writes it
pub fn no_depth() -> wgpu::DepthStencilState {
    wgpu::DepthStencilState {
        format: isard_rhi::wgpu::device::DEPTH,
        depth_write_enabled: Some(false),
        depth_compare: Some(wgpu::CompareFunction::Always),
        stencil: wgpu::StencilState::default(),
        bias: wgpu::DepthBiasState::default(),
    }
}

/// The module of a shader the page's own drawing is laid with (a raw WebGPU layer's blit, a ground layer's WGSL):
/// made on wgpu directly, past the renderer, which draws everything else from its materials
pub fn page_module(device: &wgpu::Device, shader: &isard_graphic_engine::shaders::Shader) -> wgpu::ShaderModule {
    device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(shader.label()),
        source: wgpu::ShaderSource::Wgsl(shader.source().into()),
    })
}

/// The modules of this crate all made by `page_module`: every WGSL module is a `Shader`, validated as WebGPU takes it
/// and translated to Metal (`crates/technique/graphic-engine/tests/shaders.rs`)
#[cfg(test)]
mod tests {
    /// The sources of the crate (`src/`) making a module of their own, past `page_module`
    fn modules_made_elsewhere(dir: &std::path::Path) -> Vec<String> {
        std::fs::read_dir(dir)
            .expect("the crate's sources")
            .filter_map(Result::ok)
            .flat_map(|entry| {
                let path = entry.path();

                if path.is_dir() {
                    modules_made_elsewhere(&path)
                } else if path.extension().is_some_and(|e| e == "rs")
                    && !path.ends_with("src/render.rs")
                    && std::fs::read_to_string(&path).is_ok_and(|s| s.contains(concat!("create_shader", "_module")))
                {
                    vec![path.display().to_string()]
                } else {
                    Vec::new()
                }
            })
            .collect()
    }

    #[test]
    fn every_module_is_made_here() {
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");

        assert_eq!(
            modules_made_elsewhere(&src),
            Vec::<String>::new(),
            "a module made past `page_module`"
        );
    }
}
