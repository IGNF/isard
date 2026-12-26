//! What the engine draws, each part with its pipelines and buffers

pub mod draw;
pub mod layers;
pub mod passes;
pub mod shaders;
pub mod shared;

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
    /// The pipelines of the draw lists' materials on wgpu, each made the first time it is drawn in a pass (`draw`)
    pub backend: isard_rhi::wgpu::encode::WgpuPipelines,
    pub pipelines: std::cell::RefCell<
        isard_graphic_engine::renderer::encode::MaterialPipelines<isard_rhi::wgpu::encode::WgpuPipelines>,
    >,
    /// The compute kernels' pipelines on wgpu, each made the first time it is dispatched (`engine::frame`'s dispatches)
    pub kernels: std::cell::RefCell<
        isard_graphic_engine::renderer::encode::KernelPipelines<isard_rhi::wgpu::encode::WgpuPipelines>,
    >,
    /// Reads the images with their mipmaps (trilinear: a video's single level as well)
    pub images: wgpu::Sampler,
    /// The buffers and tables the layers hold by handle (`isard_rhi::memory`)
    pub memory: isard_rhi::wgpu::memory::Memory,
}

impl Shared {
    /// For a canvas of `format` drawn with `samples` a pixel, half floats drawn into or not (`float_targets`)
    pub fn new(
        (device, queue): (&wgpu::Device, &wgpu::Queue),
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
            backend: isard_rhi::wgpu::encode::WgpuPipelines::new(device, format),
            pipelines: std::cell::RefCell::default(),
            kernels: std::cell::RefCell::default(),
            images: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("images"),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::MipmapFilterMode::Linear,
                ..Default::default()
            }),
            memory: isard_rhi::wgpu::memory::Memory::new(device, queue),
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

    /// Lets go the pipelines of the custom materials no layer holds any more (`custom::in_use`): their modules and
    /// pipelines freed, made again if one comes back
    pub fn sweep_custom(&self) {
        self.pipelines.borrow_mut().sweep_custom();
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

/// The pipeline clearing the stencil of a pass whose color is `format` at `samples` a pixel, the frame's or a scene's
/// depth (0 over the screen, nothing else written): the pass is not begun again for it (`FramePass`)
pub fn stencil_clear(device: &wgpu::Device, (format, samples): (wgpu::TextureFormat, u32)) -> wgpu::RenderPipeline {
    let module = shaders::module(device, &isard_graphic_engine::shaders::Shader::StencilClear);
    let zero = wgpu::StencilFaceState {
        compare: wgpu::CompareFunction::Always,
        fail_op: wgpu::StencilOperation::Zero,
        depth_fail_op: wgpu::StencilOperation::Zero,
        pass_op: wgpu::StencilOperation::Zero,
    };

    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("stencil clear"),
        layout: None,
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vertex"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[],
        },
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fragment"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: None,
                write_mask: wgpu::ColorWrites::empty(),
            })],
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: Some(wgpu::DepthStencilState {
            format: isard_rhi::wgpu::device::DEPTH,
            depth_write_enabled: Some(false),
            depth_compare: Some(wgpu::CompareFunction::Always),
            stencil: wgpu::StencilState {
                front: zero,
                back: zero,
                read_mask: 0xff,
                write_mask: 0xff,
            },
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: multisample(samples),
        multiview_mask: None,
        cache: None,
    })
}

/// The format of the picking pass's target (`engine::pick`): a feature's number and the layer's ordinal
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
