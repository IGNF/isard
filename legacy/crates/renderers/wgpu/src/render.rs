//! What the engine draws, each part with its pipelines and buffers

pub mod copy;
pub mod draw;
pub mod layers;
pub mod passes;
pub mod shaders;
pub mod shared;

pub use isard_graphic_engine::renderer::view::{clip_matrix, matrix};
use isard_rhi::wgpu::pipeline::ALPHA;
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
    /// The pipelines of the draw lists' materials (`draw`)
    pub materials: draw::Materials,
    pub vectors: OnceCell<Rc<layers::vectors::Pipelines>>,
    pub tiles3d: OnceCell<Rc<layers::tiles3d::draw::Pipelines>>,
    /// The mipmaps of the still images thrown or laid in the scene (`engine::images::copy_image`), and the sampler
    /// reading them (trilinear: a video's single level as well)
    #[cfg(target_arch = "wasm32")]
    pub mips: OnceCell<isard_rhi::wgpu::mips::Mips>,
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
            materials: draw::Materials::default(),
            vectors: OnceCell::new(),
            tiles3d: OnceCell::new(),
            #[cfg(target_arch = "wasm32")]
            mips: OnceCell::new(),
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

    /// The color target of a pipeline drawing into the frame (blended as `ALPHA`), or into the picking pass
    /// (`PICK_FORMAT`, not blended)
    pub fn color_target(&self, pick: bool) -> wgpu::ColorTargetState {
        wgpu::ColorTargetState {
            format: if pick { PICK_FORMAT } else { self.format },
            blend: (!pick).then_some(ALPHA),
            write_mask: wgpu::ColorWrites::ALL,
        }
    }

    /// The samples a pixel of a pipeline drawing into the frame, or into the picking pass (1)
    pub fn multisample(&self, pick: bool) -> wgpu::MultisampleState {
        multisample(if pick { 1 } else { self.samples })
    }

    /// A pipeline layout of these groups, after the view's
    /// The pipelines of custom material `id` in `pass` (`clipped`: cut by the clipping volume), its module and steps made
    /// when first asked; clones (a pipeline is a handle): the cache lets them go once no layer holds the material
    pub fn custom_steps(
        &self,
        id: isard_graphic_engine::renderer::custom::CustomId,
        pass: isard_graphic_engine::renderer::draw::Pass,
        clipped: bool,
    ) -> Vec<wgpu::RenderPipeline> {
        let steps = self.materials.custom.borrow().get(&id).map(|c| c.steps.clone());
        let steps = steps.unwrap_or_else(|| {
            let device = self.memory.device();
            let layout = Rc::new(custom_layout(
                device,
                isard_graphic_engine::renderer::custom::described(id),
            ));
            let pipeline_layout = self.pipeline_layout(device, "custom", &[&layout]);
            // A family of one: its material named once, for as long as the program runs (an id is a few bytes)
            let materials: &'static [isard_graphic_engine::renderer::draw::Material] =
                Box::leak(Box::new([isard_graphic_engine::renderer::draw::Material::Custom(id)]));
            let steps = Rc::new(draw::steps::Steps::new(
                device,
                self,
                pipeline_layout,
                ("custom", materials),
            ));

            self.materials.custom_samplers.get_or_init(|| custom_samplers(device));
            self.materials.custom.borrow_mut().insert(
                id,
                draw::Custom {
                    steps: steps.clone(),
                    layout,
                },
            );
            steps
        });

        steps
            .get(
                isard_graphic_engine::renderer::draw::Material::Custom(id),
                pass,
                clipped,
            )
            .to_vec()
    }

    /// Lets go the pipelines of the custom materials no layer holds any more (`custom::in_use`): their modules and
    /// pipelines freed, made again if one comes back
    pub fn sweep_custom(&self) {
        self.materials
            .custom
            .borrow_mut()
            .retain(|&id, _| isard_graphic_engine::renderer::custom::in_use(id));
    }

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

/// A pipeline of `module` drawing into the frame (its format and samples a pixel), blended as `ALPHA`, or into the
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
                blend: (!parts.pick).then_some(ALPHA),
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
        isard_rhi::wgpu::memory::SCENE_DEPTH_FORMAT.into(),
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
            format: isard_rhi::wgpu::device::DEPTH,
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

pub use isard_graphic_engine::renderer::draw::PICK_ID_MAX;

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
    let layout = uniform_layout(device, label, Some(size));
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
        format: isard_rhi::wgpu::device::DEPTH,
        depth_write_enabled: Some(false),
        depth_compare: Some(wgpu::CompareFunction::LessEqual),
        stencil,
        bias: wgpu::DepthBiasState::default(),
    }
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

/// Runs `make`, which creates GPU objects, and returns the exception the browser's WebGPU threw instead of letting it
/// through.
///
/// A WebGPU call throws at once when the browser cannot read its descriptor (a `TypeError`: Firefox 146 refused a
/// missing group in a pipeline layout). wgpu does not catch it, and with `panic = "abort"` a JavaScript exception
/// crosses Rust without running destructors: the export that made the call never releases its borrow of `Engine`, and
/// every later call fails with "recursive use of an object". `Function::call0` catches, so the exception comes back
/// as an `Err` that the export returns once its borrow is released. What `make` held when the exception was thrown
/// is leaked; a `OnceCell` whose initialization was interrupted stays empty and is tried again.
///
/// Errors the GPU finds later (validation, out of memory) do not throw: they go to `on_uncaptured_error`.
#[cfg(target_arch = "wasm32")]
pub(crate) fn catching<T>(make: impl FnOnce() -> T) -> Result<T, crate::host::Error> {
    use wasm_bindgen::JsCast;

    let mut make = Some(make);
    let mut value = None;
    let mut run = || value = make.take().map(|make| make());
    let call = wasm_bindgen::closure::ScopedClosure::<dyn FnMut()>::borrow_mut_aborting(&mut run);

    call.as_ref()
        .unchecked_ref::<js_sys::Function>()
        .call0(&wasm_bindgen::JsValue::NULL)?;
    drop(call);

    Ok(value.expect("call0 returned normally, so the closure ran to its end"))
}

/// Runs `make`: natively, wgpu reports its errors without throwing
#[cfg(not(target_arch = "wasm32"))]
#[expect(
    clippy::unnecessary_wraps,
    reason = "the same call as the browser's, which may throw"
)]
pub(crate) fn catching<T>(make: impl FnOnce() -> T) -> Result<T, crate::host::Error> {
    Ok(make())
}

/// The layout of a custom material's group (1): the engine's uniforms (`isard`), the layer's own, the samplers (linear,
/// nearest), its textures by their formats (filtered or not, integers, 2D or arrays)
fn custom_layout(
    device: &wgpu::Device,
    material: &isard_graphic_engine::renderer::custom::CustomMaterial,
) -> wgpu::BindGroupLayout {
    use isard_graphic_engine::renderer::custom::SAMPLERS;

    let visibility = wgpu::ShaderStages::VERTEX_FRAGMENT;
    let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
        binding,
        visibility,
        ty,
        count: None,
    };
    let uniform = wgpu::BindingType::Buffer {
        ty: wgpu::BufferBindingType::Uniform,
        has_dynamic_offset: false,
        min_binding_size: None,
    };
    let textures = material.textures.iter().zip(2..).map(|(t, binding)| {
        let sample_type = match t.format.sample() {
            "u32" => wgpu::TextureSampleType::Uint,
            "i32" => wgpu::TextureSampleType::Sint,
            _ => wgpu::TextureSampleType::Float {
                filterable: t.format.filterable(),
            },
        };

        entry(
            binding,
            wgpu::BindingType::Texture {
                sample_type,
                view_dimension: if t.array {
                    wgpu::TextureViewDimension::D2Array
                } else {
                    wgpu::TextureViewDimension::D2
                },
                multisampled: false,
            },
        )
    });
    let entries: Vec<wgpu::BindGroupLayoutEntry> = [
        entry(0, uniform),
        entry(1, uniform),
        entry(
            SAMPLERS.0,
            wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        ),
        entry(
            SAMPLERS.1,
            wgpu::BindingType::Sampler(wgpu::SamplerBindingType::NonFiltering),
        ),
    ]
    .into_iter()
    .chain(textures)
    .collect();

    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("custom"),
        entries: &entries,
    })
}

/// The custom materials' samplers: linear (`isard_linear`) and nearest (`isard_nearest`)
fn custom_samplers(device: &wgpu::Device) -> (wgpu::Sampler, wgpu::Sampler) {
    let sampler = |filter| {
        device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("custom"),
            mag_filter: filter,
            min_filter: filter,
            ..Default::default()
        })
    };

    (sampler(wgpu::FilterMode::Linear), sampler(wgpu::FilterMode::Nearest))
}
