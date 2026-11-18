//! What the engine draws, each part with its pipelines and buffers

pub mod layers;
pub mod passes;
pub mod shared;

use std::cell::OnceCell;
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
    /// The overlays' group (1, `overlay`)
    pub overlay_layout: wgpu::BindGroupLayout,
    /// The features' group (2, `features`), and a vector tile's (its uniforms a sublayer's, its line table)
    pub features_layout: wgpu::BindGroupLayout,
    pub tile_features_layout: wgpu::BindGroupLayout,
    /// Linear, clamped: the ramps, the atlases
    pub linear: wgpu::Sampler,
    /// A page table of one empty cell, and an empty pool of altitudes: bound without relief
    pub empty_page: wgpu::TextureView,
    pub empty_heights: wgpu::TextureView,
    /// An empty pool of a raster's tiles: bound without a raster draped (`draped`)
    pub empty_pool: wgpu::TextureView,
    /// Empty glyph and icon atlases: bound before the page gives its own
    pub empty_glyphs: wgpu::TextureView,
    pub empty_icons: wgpu::TextureView,
    pub lines: OnceCell<Rc<layers::features::lines::Pipelines>>,
    pub circles: OnceCell<Rc<layers::features::circles::Pipelines>>,
    pub fills: OnceCell<Rc<layers::features::fills::Pipelines>>,
    pub volumes: OnceCell<Rc<layers::features::volumes::Pipelines>>,
    pub extrusions: OnceCell<Rc<layers::extrusions::Pipelines>>,
    pub symbols: OnceCell<Rc<layers::symbols::Pipelines>>,
    pub vectors: OnceCell<Rc<layers::vectors::Pipelines>>,
    pub network: OnceCell<Rc<layers::network::Pipelines>>,
    pub flow: OnceCell<Rc<layers::flow::Pipelines>>,
    #[cfg(target_arch = "wasm32")]
    pub tiles3d: OnceCell<Rc<layers::tiles3d::draw::Pipelines>>,
    #[cfg(target_arch = "wasm32")]
    pub models: OnceCell<Rc<layers::models::Pipelines>>,
    #[cfg(target_arch = "wasm32")]
    pub points: OnceCell<Rc<layers::points::Pipelines>>,
    /// The mipmaps of the still images thrown or laid in the scene (`engine::images::copy_image`), and the sampler
    /// reading them (trilinear: a video's single level as well)
    #[cfg(target_arch = "wasm32")]
    pub mips: OnceCell<shared::mips::Mips>,
    pub images: wgpu::Sampler,
}

impl Shared {
    /// For a canvas of `format` drawn with `samples` a pixel, half floats drawn into or not (`float_targets`)
    pub fn new(
        device: &wgpu::Device,
        ((format, samples), float_targets): ((wgpu::TextureFormat, u32), bool),
        view_layout: &wgpu::BindGroupLayout,
    ) -> Self {
        Self {
            format,
            samples,
            float_targets,
            view_layout: view_layout.clone(),
            overlay_layout: shared::overlay::bind_group_layout(device),
            features_layout: layers::features::bind_group_layout(device, false),
            tile_features_layout: layers::features::bind_group_layout(device, true),
            linear: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("linear"),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            }),
            empty_page: empty_texel(device, "empty page", wgpu::TextureFormat::Rgba8Uint),
            empty_heights: layers::raster::empty(device, wgpu::TextureFormat::R32Float),
            empty_pool: layers::raster::empty(device, wgpu::TextureFormat::Rgba8Unorm),
            empty_glyphs: layers::raster::empty(device, wgpu::TextureFormat::R8Unorm),
            empty_icons: empty_texel(device, "empty icons", wgpu::TextureFormat::Rgba8Unorm),
            lines: OnceCell::new(),
            circles: OnceCell::new(),
            fills: OnceCell::new(),
            volumes: OnceCell::new(),
            extrusions: OnceCell::new(),
            symbols: OnceCell::new(),
            vectors: OnceCell::new(),
            network: OnceCell::new(),
            flow: OnceCell::new(),
            #[cfg(target_arch = "wasm32")]
            tiles3d: OnceCell::new(),
            #[cfg(target_arch = "wasm32")]
            models: OnceCell::new(),
            #[cfg(target_arch = "wasm32")]
            points: OnceCell::new(),
            #[cfg(target_arch = "wasm32")]
            mips: OnceCell::new(),
            images: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("images"),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::MipmapFilterMode::Linear,
                ..Default::default()
            }),
        }
    }

    /// What the pipelines of the frame draw into: the canvas's format and the samples a pixel
    pub fn target(&self) -> (wgpu::TextureFormat, u32) {
        (self.format, self.samples)
    }

    /// The color target of a pipeline drawing into the frame (blended as `BLEND`), or into the picking pass
    /// (`PICK_FORMAT`, not blended)
    pub fn color_target(&self, pick: bool) -> wgpu::ColorTargetState {
        wgpu::ColorTargetState {
            format: if pick { PICK_FORMAT } else { self.format },
            blend: (!pick).then_some(BLEND),
            write_mask: wgpu::ColorWrites::ALL,
        }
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

/// A 2D texture of one texel of `format`, bound where there is nothing to read
fn empty_texel(device: &wgpu::Device, label: &str, format: wgpu::TextureFormat) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
        .create_view(&wgpu::TextureViewDescriptor::default())
}

/// A 4 × 4 matrix of the view (column-major, `f64`) as WGSL takes it: `f32`, its clip depth from WebGL's -1 to 1
/// moved to WebGPU's 0 to 1 (`z' = (z + w) / 2`)
pub fn clip_matrix(m: &glam::DMat4) -> [f32; 16] {
    let depth = glam::DMat4::from_cols_array(&[
        1.0, 0.0, 0.0, 0.0, //
        0.0, 1.0, 0.0, 0.0, //
        0.0, 0.0, 0.5, 0.0, //
        0.0, 0.0, 0.5, 1.0,
    ]);

    (depth * *m).as_mat4().to_cols_array()
}

/// A 4 × 4 matrix as it is (`f32`), the inverse of the view as the sky reads it
pub fn matrix(m: &glam::DMat4) -> [f32; 16] {
    m.as_mat4().to_cols_array()
}

/// A vector of the local frame (`f64`) and a fourth number as a shader's `vec4<f32>`
pub fn axis(v: glam::DVec3, w: f64) -> [f32; 4] {
    [v.x as f32, v.y as f32, v.z as f32, w as f32]
}

/// Blending over what is drawn (alpha, the color's alpha kept for the canvas): as the WebGL2 engine's
pub const BLEND: wgpu::BlendState = wgpu::BlendState {
    color: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::SrcAlpha,
        dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
        operation: wgpu::BlendOperation::Add,
    },
    alpha: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
        operation: wgpu::BlendOperation::Add,
    },
};

/// What a pipeline of the layers draws with: its vertex entry point and buffers, its fragment entry point, its
/// primitives, its depth and stencil, the colors it writes
pub struct PipelineParts<'a> {
    pub label: &'a str,
    pub vertex: &'a str,
    pub buffers: &'a [Option<wgpu::VertexBufferLayout<'a>>],
    pub fragment: &'a str,
    pub topology: wgpu::PrimitiveTopology,
    pub depth_stencil: wgpu::DepthStencilState,
    pub write_mask: wgpu::ColorWrites,
    /// Into the picking pass (`PICK_FORMAT`, single sampled, not blended), else the frame
    pub pick: bool,
}

/// A pipeline of `module` drawing into the frame (its format and samples a pixel), blended as `BLEND`, or into the
/// picking pass (`PipelineParts::pick`)
pub fn pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    module: &wgpu::ShaderModule,
    target: (wgpu::TextureFormat, u32),
    parts: PipelineParts,
) -> wgpu::RenderPipeline {
    pipeline_with(device, layout, module, target, parts, &[])
}

/// The same with the overrides `constants` of its fragment shader (`clip_constant`)
pub fn pipeline_with(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    module: &wgpu::ShaderModule,
    target: (wgpu::TextureFormat, u32),
    parts: PipelineParts,
    constants: &[(&str, f64)],
) -> wgpu::RenderPipeline {
    let (format, samples) = if parts.pick { (PICK_FORMAT, 1) } else { target };

    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(parts.label),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module,
            entry_point: Some(parts.vertex),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: parts.buffers,
        },
        fragment: Some(wgpu::FragmentState {
            module,
            entry_point: Some(parts.fragment),
            compilation_options: wgpu::PipelineCompilationOptions {
                constants,
                ..Default::default()
            },
            // The picking pass's colors not blended: a feature's number and the layer's ordinal
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: (!parts.pick).then_some(BLEND),
                write_mask: parts.write_mask,
            })],
        }),
        primitive: wgpu::PrimitiveState {
            topology: parts.topology,
            ..Default::default()
        },
        depth_stencil: Some(parts.depth_stencil),
        multisample: multisample(samples),
        multiview_mask: None,
        cache: None,
    })
}

/// The pipeline clearing the frame's stencil (0 over the screen, nothing else written): the frame's pass is not begun
/// again for it (`FramePass`)
pub fn stencil_clear(device: &wgpu::Device, (format, samples): (wgpu::TextureFormat, u32)) -> wgpu::RenderPipeline {
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("stencil clear"),
        source: wgpu::ShaderSource::Wgsl(
            "@vertex fn vertex(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
  return vec4<f32>(f32((i << 1u) & 2u) * 2.0 - 1.0, f32(i & 2u) * 2.0 - 1.0, 0.0, 1.0);
}
@fragment fn fragment() -> @location(0) vec4<f32> { return vec4<f32>(0.0); }"
                .into(),
        ),
    });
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
            format: crate::gpu::DEPTH,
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

/// A layer's pipelines in two variants: as drawn without a clipping volume, and cut by it (`CLIPPED` in `view.wgsl`: its
/// `discard` would cost the GPU its hidden surface removal in every frame), the second made the first time a box is set
pub struct Clippable<T> {
    plain: T,
    clipped: OnceCell<T>,
    make: Box<dyn Fn(bool) -> T>,
}

impl<T> Clippable<T> {
    /// The plain variant made now by `make(false)`, the clipped one by `make(true)` when first asked
    pub fn new(make: impl Fn(bool) -> T + 'static) -> Self {
        Self {
            plain: make(false),
            clipped: OnceCell::new(),
            make: Box::new(make),
        }
    }

    pub fn get(&self, clipped: bool) -> &T {
        if clipped {
            self.clipped.get_or_init(|| (self.make)(true))
        } else {
            &self.plain
        }
    }
}

/// The override of a pipeline cut by the clipping volume, or not (`CLIPPED` in `view.wgsl`)
#[must_use]
pub fn clip_constant(clipped: bool) -> (&'static str, f64) {
    ("CLIPPED", if clipped { 1.0 } else { 0.0 })
}

/// The format of a scene's depth in a color (`view.wgsl`'s `fragment_depth`)
pub const SCENE_DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// A pipeline drawing the depth of solid surfaces alone into a scene's depth (`engine::scene`: the sun's map, the
/// camera's): `vertex` of `module` with its `buffers`, the depth in a color too by `fragment` (`fragment_depth`, after
/// `view.wgsl`; a layer the clipping volume cuts, its own, `clipped` its variant cut by it), single sampled, depth
/// tested and written; `stencil` for the 3D Tiles' stand-ins
pub fn depth_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    (module, vertex, fragment, clipped): (&wgpu::ShaderModule, &str, &str, bool),
    buffers: &[Option<wgpu::VertexBufferLayout>],
    primitive: wgpu::PrimitiveState,
    stencil: wgpu::StencilState,
) -> wgpu::RenderPipeline {
    depth_writing(
        device,
        layout,
        (module, vertex, fragment, clipped),
        buffers,
        (primitive, stencil),
        SCENE_DEPTH_FORMAT.into(),
    )
}

/// The same depth alone into the picking pass (`engine::pick`), its color left: what stands before the layers picked
/// (the hills) hides them
pub fn pick_depth_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    (module, vertex): (&wgpu::ShaderModule, &str),
    buffers: &[Option<wgpu::VertexBufferLayout>],
    primitive: wgpu::PrimitiveState,
) -> wgpu::RenderPipeline {
    depth_writing(
        device,
        layout,
        (module, vertex, "fragment_depth", false),
        buffers,
        (primitive, wgpu::StencilState::default()),
        wgpu::ColorTargetState {
            format: PICK_FORMAT,
            blend: None,
            write_mask: wgpu::ColorWrites::empty(),
        },
    )
}

/// A pipeline writing the depth of solid surfaces, single sampled, into `target` too (`fragment_depth`)
fn depth_writing(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    (module, vertex, fragment, clipped): (&wgpu::ShaderModule, &str, &str, bool),
    buffers: &[Option<wgpu::VertexBufferLayout>],
    (primitive, stencil): (wgpu::PrimitiveState, wgpu::StencilState),
    target: wgpu::ColorTargetState,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("depth"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module,
            entry_point: Some(vertex),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers,
        },
        fragment: Some(wgpu::FragmentState {
            module,
            entry_point: Some(fragment),
            compilation_options: wgpu::PipelineCompilationOptions {
                constants: &[clip_constant(clipped)],
                ..Default::default()
            },
            targets: &[Some(target)],
        }),
        primitive,
        depth_stencil: Some(wgpu::DepthStencilState {
            format: crate::gpu::DEPTH,
            depth_write_enabled: Some(true),
            depth_compare: Some(wgpu::CompareFunction::LessEqual),
            stencil,
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    })
}

/// The depth of a layer's lights at night: added on the very surfaces drawn before them (the same vertex shader, an
/// `@invariant` position), not written
pub fn lights_depth() -> wgpu::DepthStencilState {
    wgpu::DepthStencilState {
        format: crate::gpu::DEPTH,
        depth_write_enabled: Some(false),
        depth_compare: Some(wgpu::CompareFunction::Equal),
        stencil: wgpu::StencilState::default(),
        bias: wgpu::DepthBiasState::default(),
    }
}

/// Adding a layer's lights at night (`Layer::encode_lights`): over what is drawn, the alpha kept
pub const ADD: wgpu::BlendState = wgpu::BlendState {
    color: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::One,
        operation: wgpu::BlendOperation::Add,
    },
    alpha: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::Zero,
        dst_factor: wgpu::BlendFactor::One,
        operation: wgpu::BlendOperation::Add,
    },
};

/// Multiplied into the frame, its alpha kept (the shadows and the night, a viewshed's tint)
pub const MULTIPLY: wgpu::BlendState = wgpu::BlendState {
    color: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::Dst,
        dst_factor: wgpu::BlendFactor::Zero,
        operation: wgpu::BlendOperation::Add,
    },
    alpha: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::Zero,
        dst_factor: wgpu::BlendFactor::One,
        operation: wgpu::BlendOperation::Add,
    },
};

/// Handles of the picking pass (24 bits)
#[cfg(target_arch = "wasm32")]
pub const PICK_ID_MAX: u32 = 1 << 24;

/// The format of the picking pass's target (`engine::pick`): a feature's number and the layer's ordinal
pub const PICK_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// Drawn with `samples` a pixel (the frame's, or 1 off it)
pub fn multisample(samples: u32) -> wgpu::MultisampleState {
    wgpu::MultisampleState {
        count: samples,
        ..Default::default()
    }
}

/// The stages reading the groups of uniforms: the vertex and fragment shaders, and the compute ones on WebGPU (the
/// projection of the 3D Tiles' splats; the WebGL2 fallback has none)
pub const UNIFORM_STAGES: wgpu::ShaderStages = if cfg!(feature = "webgl") {
    wgpu::ShaderStages::VERTEX_FRAGMENT
} else {
    wgpu::ShaderStages::VERTEX_FRAGMENT.union(wgpu::ShaderStages::COMPUTE)
};

/// The layout of a group of one uniform buffer (binding 0, `UNIFORM_STAGES`)
pub fn uniform_layout(device: &wgpu::Device, label: &str) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some(label),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: UNIFORM_STAGES,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }],
    })
}

/// A uniform buffer of `size` bytes, its bind group layout (`uniform_layout`) and its bind group
pub fn uniforms(
    device: &wgpu::Device,
    label: &str,
    size: u64,
) -> (wgpu::Buffer, wgpu::BindGroupLayout, wgpu::BindGroup) {
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let layout = uniform_layout(device, label);
    let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some(label),
        layout: &layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: buffer.as_entire_binding(),
        }],
    });

    (buffer, layout, group)
}

/// The depth of a pipeline drawn over the ground, hidden by the hills and what was drawn solid before (`LessEqual`),
/// writing none; `stencil` as it says
pub fn occluded(stencil: wgpu::StencilState) -> wgpu::DepthStencilState {
    wgpu::DepthStencilState {
        format: crate::gpu::DEPTH,
        depth_write_enabled: Some(false),
        depth_compare: Some(wgpu::CompareFunction::LessEqual),
        stencil,
        bias: wgpu::DepthBiasState::default(),
    }
}

/// The depth of a pipeline drawn in the frame's pass that neither tests nor writes it
pub fn no_depth() -> wgpu::DepthStencilState {
    wgpu::DepthStencilState {
        format: crate::gpu::DEPTH,
        depth_write_enabled: Some(false),
        depth_compare: Some(wgpu::CompareFunction::Always),
        stencil: wgpu::StencilState::default(),
        bias: wgpu::DepthBiasState::default(),
    }
}

/// The layers of a texture array of `n`: `wgpu`'s WebGL2 fallback guesses an array's kind from its layers, a 2D texture
/// for one and a cube array for a multiple of 6 (square), which an array's binding refuses: one more layer then
pub fn array_layers(n: u32) -> u32 {
    let n = n.max(2);

    if n.is_multiple_of(6) { n + 1 } else { n }
}
