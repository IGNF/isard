//! The render and compute passes' commands (`encode::RenderPass`, `encode::ComputePass`) and the pipelines
//! (`encode::Pipelines`) on wgpu. A module's groups'
//! layouts are made from what its WGSL declares (`crate::reflect`, read when the code is written), as Metal's backend reads its slots: its uniforms at binding 0 read
//! at the draw's offset (dynamic, as large as the module's structure), its other buffers, its textures of the kind it
//! declares (filterable when a linear sampler samples them), its samplers by their kind and name (compared, the nearest
//! texel for `isard_nearest`, else linear). Modules declaring the same group share its layout, so a group made once
//! (kept by the memory, `Memory::try_group`) is bound for each of them. A group's empty binding takes an empty texture
//! of its kind (`Defaults`).
//!
//! Systems level, wgpu's side: it knows no layer, no material and no pass of the frame.

use super::device::DEPTH;
use super::frame::Frame;
use super::memory::{GroupKey, Memory, Objects, target_format};
use super::pipeline::{attributes, blend, buffer, compare, primitive, stencil};
use crate::encode::{Attachments, ColorFormat, Commands, ComputePass, PassInto, Pipelines, RenderPass, TimedPart};
use crate::memory::{Buffer, Group, Image, Wrap};
use crate::pipeline::{Blend, Compare, STENCIL_CLEAR, Stencil, Step, Topology, Vertices, Winding};
use crate::reflect::{Binding, Dimension, Reflected, Sample, Sampling};
use std::borrow::BorrowMut;
use std::cell::{OnceCell, RefCell};
use std::rc::Rc;

/// The format of `ColorFormat::Rgba8`
pub const RGBA8: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// A group's layout, as one or more modules declare it: its number among the layouts made, its bindings
pub struct GroupLayout {
    id: u32,
    bindings: Vec<(u32, Binding)>,
    layout: wgpu::BindGroupLayout,
    /// Its group when it binds nothing of the memory's (samplers, empty textures): made once
    alone: OnceCell<wgpu::BindGroup>,
}

/// A module made, its resources read from its WGSL (`Reflected`)
pub struct Module {
    shader: wgpu::ShaderModule,
    /// Its overrides' values
    constants: Vec<(String, f64)>,
    reflected: Reflected,
}

/// A step's pipeline and the layouts of the groups its entry points read, by group
pub struct Pipeline {
    pub(super) pipeline: wgpu::RenderPipeline,
    groups: Rc<[Rc<GroupLayout>]>,
}

/// A compute kernel's pipeline and the layouts of the groups its entry point reads, by group
pub struct Kernel {
    pipeline: wgpu::ComputePipeline,
    groups: Rc<[Rc<GroupLayout>]>,
}

/// The pipelines on a device, the frame's colors of `frame`'s format; the groups' layouts made so far, and what a group
/// leaves empty is bound with
pub struct WgpuPipelines {
    device: wgpu::Device,
    frame: wgpu::TextureFormat,
    layouts: RefCell<Vec<(Vec<wgpu::BindGroupLayoutEntry>, Rc<GroupLayout>)>>,
    defaults: Defaults,
    /// The pipelines drawing 0 into the stencil of a pass, by its color's format and its samples (`stencil_clear`)
    stencil_clears: RefCell<Vec<(wgpu::TextureFormat, u32, Rc<Pipeline>)>>,
}

impl WgpuPipelines {
    /// The pipelines on `device`, drawing the frame's colors in `frame`
    #[must_use]
    pub fn new(device: &wgpu::Device, frame: wgpu::TextureFormat) -> Self {
        Self {
            device: device.clone(),
            frame,
            layouts: RefCell::default(),
            defaults: Defaults::new(device),
            stencil_clears: RefCell::default(),
        }
    }

    /// The pipeline drawing 0 into the stencil of a pass of one color in `color`, `samples` a pixel, its depth the
    /// frame's format (the frame's own, a scene's depth, the picking pass): nothing else written. Made the first time
    pub(super) fn stencil_clear(&self, color: wgpu::TextureFormat, samples: u32) -> Result<Rc<Pipeline>, String> {
        if let Some((.., pipeline)) = self
            .stencil_clears
            .borrow()
            .iter()
            .find(|(c, s, _)| (*c, *s) == (color, samples))
        {
            return Ok(pipeline.clone());
        }

        let reflected = Reflected {
            resources: Vec::new(),
            uses: ["vertex", "fragment"]
                .map(|entry| (entry.to_owned(), Vec::new()))
                .into(),
        };
        let screen = Vertices {
            buffers: &[],
            topology: Topology::Triangles,
            front: Winding::Counterclockwise,
            cull: false,
        };
        let step = Step {
            vertex: "vertex",
            fragment: "fragment",
            depth_write: false,
            compare: Compare::Always,
            stencil: Stencil::Clear,
            colors: false,
            blend: Blend::Replace,
        };
        let module = self.module(STENCIL_CLEAR, &reflected, &[])?;
        let pipeline = Rc::new(self.pipeline_into(&module, screen, (&[color], Some(DEPTH), samples), &step)?);

        self.stencil_clears
            .borrow_mut()
            .push((color, samples, pipeline.clone()));

        Ok(pipeline)
    }

    /// The layout of `entries`, made the first time
    fn group_layout(&self, entries: Vec<wgpu::BindGroupLayoutEntry>, bindings: Vec<(u32, Binding)>) -> Rc<GroupLayout> {
        let mut layouts = self.layouts.borrow_mut();

        if let Some((_, layout)) = layouts.iter().find(|(made, _)| *made == entries) {
            return layout.clone();
        }

        let layout = Rc::new(GroupLayout {
            id: u32::try_from(layouts.len() + 1).unwrap_or(u32::MAX),
            bindings,
            layout: self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("reflected"),
                entries: &entries,
            }),
            alone: OnceCell::new(),
        });

        layouts.push((entries, layout.clone()));

        layout
    }
}

impl WgpuPipelines {
    /// The pipeline of `step` into a pass of `colors` and `depth`, `samples` a pixel (`Pipelines::pipeline`)
    fn pipeline_into(
        &self,
        module: &Module,
        vertices: Vertices,
        (colors, depth, samples): (&[wgpu::TextureFormat], Option<wgpu::TextureFormat>, u32),
        step: &Step,
    ) -> Result<Pipeline, String> {
        let groups = self.groups(&module.reflected, step)?;
        let layouts: Vec<Option<&wgpu::BindGroupLayout>> = groups.iter().map(|g| Some(&g.layout)).collect();
        let layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some(step.fragment),
            bind_group_layouts: &layouts,
            immediate_size: 0,
        });
        let attributes: Vec<Vec<wgpu::VertexAttribute>> = vertices.buffers.iter().map(attributes).collect();
        let buffers: Vec<Option<wgpu::VertexBufferLayout>> = vertices
            .buffers
            .iter()
            .zip(&attributes)
            .map(|(b, a)| Some(buffer(b, a)))
            .collect();
        let targets: Vec<Option<wgpu::ColorTargetState>> = colors
            .iter()
            .map(|&format| {
                Some(wgpu::ColorTargetState {
                    format,
                    blend: blend(step.blend),
                    write_mask: if step.colors {
                        wgpu::ColorWrites::ALL
                    } else {
                        wgpu::ColorWrites::empty()
                    },
                })
            })
            .collect();
        let constants: Vec<(&str, f64)> = module.constants.iter().map(|(n, v)| (n.as_str(), *v)).collect();
        let options = wgpu::PipelineCompilationOptions {
            constants: &constants,
            ..Default::default()
        };

        // An error of wgpu's (the browser's answering later) goes to the device's handler, which reports it
        let pipeline = self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(step.fragment),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &module.shader,
                entry_point: Some(step.vertex),
                compilation_options: options.clone(),
                buffers: &buffers,
            },
            fragment: Some(wgpu::FragmentState {
                module: &module.shader,
                entry_point: Some(step.fragment),
                compilation_options: options,
                targets: &targets,
            }),
            primitive: primitive(&vertices),
            depth_stencil: depth.map(|format| wgpu::DepthStencilState {
                format,
                depth_write_enabled: Some(step.depth_write),
                depth_compare: Some(compare(step.compare)),
                stencil: stencil(step.stencil),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: samples,
                ..Default::default()
            },
            multiview_mask: None,
            cache: None,
        });

        Ok(Pipeline {
            pipeline,
            groups: groups.into(),
        })
    }

    /// The layouts of the groups `step`'s entry points read, by group up to the last they read: a module's entry
    /// points may declare the same binding differently, and a group no draw binds must not be in the pipeline's layout.
    /// A buffer they write is seen by the fragments alone (a vertex writes none)
    fn groups(&self, reflected: &Reflected, step: &Step) -> Result<Vec<Rc<GroupLayout>>, String> {
        let (vertex, fragment) = (uses(reflected, step.vertex)?, uses(reflected, step.fragment)?);

        Ok(self.layouts(reflected, |k, binding| match (vertex[k], fragment[k]) {
            (false, false) => None,
            _ if binding == (Binding::Storage { read_only: false }) => Some(wgpu::ShaderStages::FRAGMENT),
            _ => Some(wgpu::ShaderStages::VERTEX_FRAGMENT),
        }))
    }

    /// The layouts of the groups the compute entry point `entry` reads, by group up to the last it reads
    fn kernel_groups(&self, reflected: &Reflected, entry: &str) -> Result<Vec<Rc<GroupLayout>>, String> {
        let used = uses(reflected, entry)?;

        Ok(self.layouts(reflected, |k, _| used[k].then_some(wgpu::ShaderStages::COMPUTE)))
    }

    /// The layouts of the groups of the resources `visibility` gives a stage (none: not read), by group
    fn layouts(
        &self,
        reflected: &Reflected,
        visibility: impl Fn(usize, Binding) -> Option<wgpu::ShaderStages>,
    ) -> Vec<Rc<GroupLayout>> {
        let mut groups: Vec<Vec<(u32, Binding, wgpu::ShaderStages)>> = Vec::new();

        for (k, &(group, at, binding)) in reflected.resources.iter().enumerate() {
            let Some(visibility) = visibility(k, binding) else {
                continue;
            };
            let group = group as usize;

            if groups.len() <= group {
                groups.resize_with(group + 1, Vec::new);
            }
            groups[group].push((at, binding, visibility));
        }

        groups
            .into_iter()
            .map(|mut bindings| {
                bindings.sort_by_key(|&(at, ..)| at);

                let entries = bindings
                    .iter()
                    .map(|&(at, binding, visibility)| wgpu::BindGroupLayoutEntry {
                        visibility,
                        ..entry(at, binding)
                    })
                    .collect();

                self.group_layout(
                    entries,
                    bindings.iter().map(|&(at, binding, _)| (at, binding)).collect(),
                )
            })
            .collect()
    }
}

/// Which resources of `reflected` its entry point `name` reads, in the order of its resources
fn uses<'r>(reflected: &'r Reflected, name: &str) -> Result<&'r [bool], String> {
    reflected
        .uses
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, used)| used.as_slice())
        .ok_or_else(|| format!("no entry point {name}"))
}

impl Pipelines for WgpuPipelines {
    type Module = Module;
    type Pipeline = Pipeline;
    type Kernel = Kernel;

    fn module(&self, wgsl: &str, reflected: &Reflected, constants: &[(&str, f64)]) -> Result<Module, String> {
        Ok(Module {
            reflected: reflected.clone(),
            shader: self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: None,
                source: wgpu::ShaderSource::Wgsl(wgsl.into()),
            }),
            constants: constants
                .iter()
                .map(|&(name, value)| (name.to_owned(), value))
                .collect(),
        })
    }

    fn pipeline(
        &self,
        module: &Module,
        vertices: Vertices,
        attachments: Attachments<'_>,
        step: &Step,
    ) -> Result<Pipeline, String> {
        let colors: Vec<wgpu::TextureFormat> = attachments
            .colors
            .iter()
            .map(|color| match *color {
                ColorFormat::Frame => self.frame,
                ColorFormat::Rgba8 => RGBA8,
                ColorFormat::Bgra8 => wgpu::TextureFormat::Bgra8Unorm,
                ColorFormat::Rgba16Float => wgpu::TextureFormat::Rgba16Float,
                ColorFormat::Target(format) => target_format(format),
            })
            .collect();
        let depth = attachments.depth.map(target_format);

        self.pipeline_into(module, vertices, (&colors, depth, attachments.samples), step)
    }

    fn kernel(&self, module: &Module, entry: &str) -> Result<Kernel, String> {
        let groups = self.kernel_groups(&module.reflected, entry)?;
        let layouts: Vec<Option<&wgpu::BindGroupLayout>> = groups.iter().map(|g| Some(&g.layout)).collect();
        let layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some(entry),
            bind_group_layouts: &layouts,
            immediate_size: 0,
        });
        let constants: Vec<(&str, f64)> = module.constants.iter().map(|(n, v)| (n.as_str(), *v)).collect();
        // An error of wgpu's (the browser's answering later) goes to the device's handler, which reports it
        let pipeline = self.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some(entry),
            layout: Some(&layout),
            module: &module.shader,
            entry_point: Some(entry),
            compilation_options: wgpu::PipelineCompilationOptions {
                constants: &constants,
                ..Default::default()
            },
            cache: None,
        });

        Ok(Kernel {
            pipeline,
            groups: groups.into(),
        })
    }
}

/// wgpu's sample type of `sample`
const fn sample_type(sample: Sample) -> wgpu::TextureSampleType {
    match sample {
        Sample::Float { filterable } => wgpu::TextureSampleType::Float { filterable },
        Sample::Uint => wgpu::TextureSampleType::Uint,
        Sample::Sint => wgpu::TextureSampleType::Sint,
        Sample::Depth => wgpu::TextureSampleType::Depth,
    }
}

/// wgpu's view dimension of `dimension`
const fn view_dimension(dimension: Dimension) -> wgpu::TextureViewDimension {
    match dimension {
        Dimension::D1 => wgpu::TextureViewDimension::D1,
        Dimension::D2 => wgpu::TextureViewDimension::D2,
        Dimension::D2Array => wgpu::TextureViewDimension::D2Array,
        Dimension::D3 => wgpu::TextureViewDimension::D3,
        Dimension::Cube => wgpu::TextureViewDimension::Cube,
        Dimension::CubeArray => wgpu::TextureViewDimension::CubeArray,
    }
}

/// The layout's entry of `binding`, seen by both stages (a layout shared by modules reading it in either)
fn entry(at: u32, binding: Binding) -> wgpu::BindGroupLayoutEntry {
    let ty = match binding {
        Binding::Uniforms(size) => wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: true,
            min_binding_size: wgpu::BufferSize::new(size),
        },
        Binding::Uniform => wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        Binding::Storage { read_only } => wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        Binding::Texture(sample, dimension) => wgpu::BindingType::Texture {
            sample_type: sample_type(sample),
            view_dimension: view_dimension(dimension),
            multisampled: false,
        },
        Binding::Sampler(Sampling::Linear) => wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        Binding::Sampler(Sampling::Nearest) => wgpu::BindingType::Sampler(wgpu::SamplerBindingType::NonFiltering),
        Binding::Sampler(Sampling::Comparison) => wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
    };

    wgpu::BindGroupLayoutEntry {
        binding: at,
        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
        ty,
        count: None,
    }
}

/// wgpu's name of a wrap
const fn address_mode(wrap: Wrap) -> wgpu::AddressMode {
    match wrap {
        Wrap::Clamp => wgpu::AddressMode::ClampToEdge,
        Wrap::Repeat => wgpu::AddressMode::Repeat,
        Wrap::Mirror => wgpu::AddressMode::MirrorRepeat,
    }
}

/// What a group leaves empty is bound with: the samplers (the groups bind none) and an empty texture of each kind,
/// made the first time one is asked
struct Defaults {
    /// Linear, by the number of its wrap along u, then along v
    linear: [[wgpu::Sampler; 3]; 3],
    nearest: wgpu::Sampler,
    compare: wgpu::Sampler,
    textures: RefCell<Vec<((wgpu::TextureSampleType, wgpu::TextureViewDimension), wgpu::TextureView)>>,
}

impl Defaults {
    fn new(device: &wgpu::Device) -> Self {
        let linear = |[u, v]: [Wrap; 2]| {
            device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("linear"),
                address_mode_u: address_mode(u),
                address_mode_v: address_mode(v),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::MipmapFilterMode::Linear,
                ..Default::default()
            })
        };
        let sampler = |label, filter, mipmap_filter, compare| {
            device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some(label),
                mag_filter: filter,
                min_filter: filter,
                mipmap_filter,
                compare,
                ..Default::default()
            })
        };

        Self {
            linear: Wrap::ALL.map(|u| Wrap::ALL.map(|v| linear([u, v]))),
            nearest: sampler(
                "nearest",
                wgpu::FilterMode::Nearest,
                wgpu::MipmapFilterMode::Nearest,
                None,
            ),
            compare: sampler(
                "compared",
                wgpu::FilterMode::Linear,
                wgpu::MipmapFilterMode::Nearest,
                Some(wgpu::CompareFunction::LessEqual),
            ),
            textures: RefCell::default(),
        }
    }

    /// The sampler of a binding, a linear one wrapping as its group says
    const fn sampler(&self, sampling: Sampling, [u, v]: [Wrap; 2]) -> &wgpu::Sampler {
        match sampling {
            Sampling::Linear => &self.linear[u.number() as usize][v.number() as usize],
            Sampling::Nearest => &self.nearest,
            Sampling::Comparison => &self.compare,
        }
    }

    /// An empty texture of `kind` (one texel), made on `device` the first time
    fn texture(
        &self,
        device: &wgpu::Device,
        kind: (wgpu::TextureSampleType, wgpu::TextureViewDimension),
    ) -> wgpu::TextureView {
        if let Some((_, view)) = self.textures.borrow().iter().find(|(k, _)| *k == kind) {
            return view.clone();
        }

        let (sample_type, view_dimension) = kind;
        let format = match sample_type {
            wgpu::TextureSampleType::Uint => wgpu::TextureFormat::Rgba8Uint,
            wgpu::TextureSampleType::Sint => wgpu::TextureFormat::Rgba8Sint,
            wgpu::TextureSampleType::Depth => wgpu::TextureFormat::Depth32Float,
            wgpu::TextureSampleType::Float { .. } => wgpu::TextureFormat::Rgba8Unorm,
        };
        let (dimension, layers) = match view_dimension {
            wgpu::TextureViewDimension::D1 => (wgpu::TextureDimension::D1, 1),
            wgpu::TextureViewDimension::D3 => (wgpu::TextureDimension::D3, 1),
            wgpu::TextureViewDimension::Cube | wgpu::TextureViewDimension::CubeArray => (wgpu::TextureDimension::D2, 6),
            wgpu::TextureViewDimension::D2 | wgpu::TextureViewDimension::D2Array => (wgpu::TextureDimension::D2, 1),
        };
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("empty"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: layers,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(view_dimension),
            ..Default::default()
        });

        self.textures.borrow_mut().push((kind, view.clone()));

        view
    }
}

/// The whole of `buffer`, its size said: left out (`as_entire_binding`), wgpu's Metal backend takes that of its own
/// allocation, a few bytes larger for a buffer also read as vertices, and `arrayLength` counts one element too many
fn whole(buffer: &wgpu::Buffer) -> wgpu::BindingResource<'_> {
    wgpu::BindingResource::Buffer(wgpu::BufferBinding {
        buffer,
        offset: 0,
        size: wgpu::BufferSize::new(buffer.size()),
    })
}

/// `group` made in `layout`: its uniforms from 0 (`size` bytes, the draw's offset given when it is bound), its other
/// objects at their bindings, an empty texture of its kind where it leaves one empty, the backend's samplers. None when
/// a buffer it binds is gone
fn make_group(
    (pipelines, objects): (&WgpuPipelines, &Objects),
    layout: &GroupLayout,
    group: &Group<'_>,
) -> Option<wgpu::BindGroup> {
    let object = |at: u32| {
        (at as usize)
            .checked_sub(1)
            .and_then(|i| group.objects.get(i).copied().flatten())
    };
    let textures: Vec<Option<wgpu::TextureView>> = layout
        .bindings
        .iter()
        .map(|&(at, binding)| match binding {
            Binding::Texture(kind, dimension) => {
                Some(object(at).and_then(|o| objects.view(o).cloned()).unwrap_or_else(|| {
                    pipelines
                        .defaults
                        .texture(&pipelines.device, (sample_type(kind), view_dimension(dimension)))
                }))
            }
            _ => None,
        })
        .collect();
    let entries = layout
        .bindings
        .iter()
        .zip(&textures)
        .map(|(&(at, binding), texture)| {
            let resource = match binding {
                Binding::Uniforms(size) => wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: objects.buffer(group.uniforms?),
                    offset: 0,
                    size: wgpu::BufferSize::new(size),
                }),
                Binding::Uniform | Binding::Storage { .. } if at == 0 => whole(objects.buffer(group.uniforms?)),
                Binding::Uniform | Binding::Storage { .. } => whole(objects.buffer_of(object(at)?)?),
                Binding::Texture(..) => wgpu::BindingResource::TextureView(texture.as_ref()?),
                Binding::Sampler(sampling) => {
                    wgpu::BindingResource::Sampler(pipelines.defaults.sampler(sampling, group.wrap))
                }
            };

            Some(wgpu::BindGroupEntry { binding: at, resource })
        })
        .collect::<Option<Vec<_>>>()?;

    Some(pipelines.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("reflected"),
        layout: &layout.layout,
        entries: &entries,
    }))
}

/// A render pass being recorded on wgpu: the pass, the memory its groups' objects are in, the pipelines (the empty
/// objects), its size (the scissor's); the groups bound under the pipeline set, not bound again while they stay the
/// same (the tiles of a vector style share their sublayer's)
pub struct WgpuPass<'a, 'p> {
    pass: &'a mut wgpu::RenderPass<'p>,
    /// Its color's format and its samples when its depth has a stencil a layer may ask clear, by drawing 0 over it
    /// (`WgpuPipelines::stencil_clear`); None for a pass whose layers never do
    stencil: Option<(wgpu::TextureFormat, u32)>,
    memory: &'a Memory,
    pipelines: &'a WgpuPipelines,
    size: (u32, u32),
    /// The layouts of the groups the pipeline set reads
    groups: Rc<[Rc<GroupLayout>]>,
    bound: [Option<(wgpu::BindGroup, u32)>; 4],
}

impl<'a, 'p> WgpuPass<'a, 'p> {
    /// `pass` of `size`; `stencil`: its color's format and its samples, when its layers may ask its stencil clear
    pub fn new(
        pass: &'a mut wgpu::RenderPass<'p>,
        stencil: Option<(wgpu::TextureFormat, u32)>,
        (memory, pipelines): (&'a Memory, &'a WgpuPipelines),
        size: (u32, u32),
    ) -> Self {
        Self {
            pass,
            stencil,
            memory,
            pipelines,
            size,
            groups: Rc::new([]),
            bound: Default::default(),
        }
    }

    /// The wgpu pass under it, for the engine's layers that still draw through wgpu themselves (as Bevy's
    /// `TrackedRenderPass::wgpu_pass`); what it had bound forgotten, as they may bind other groups
    pub fn raw(&mut self) -> &mut wgpu::RenderPass<'p> {
        self.bound = Default::default();
        self.pass
    }
}

impl RenderPass<WgpuPipelines> for WgpuPass<'_, '_> {
    fn set_pipeline(&mut self, pipeline: &Pipeline) {
        self.pass.set_pipeline(&pipeline.pipeline);
        self.groups = pipeline.groups.clone();
        self.bound = Default::default();
    }

    /// Binds `group` in the layout the pipeline set reads it in (the module's entry points may read it otherwise); a
    /// group the pipeline does not read is not bound
    fn bind(&mut self, _module: &Module, index: u32, group: &Group<'_>) {
        let groups = self.groups.clone();
        let Some(layout) = groups.get(index as usize) else {
            return;
        };
        let Some(made) = bind_group((self.memory, self.pipelines), layout, group) else {
            // A buffer it binds is gone: its draws fail wgpu's validation, which reports it
            return;
        };
        let offset = group.offset.unwrap_or(0);
        let offsets = [offset];
        let last = &mut self.bound[index as usize];

        if last.as_ref().is_none_or(|(g, o)| *g != made || *o != offset) {
            self.pass.set_bind_group(index, &made, dynamic_offset(layout, &offsets));
            *last = Some((made, offset));
        }
    }

    fn vertex_buffer(&mut self, slot: u32, buffer: &Buffer, offset: u64) {
        let objects = self.memory.objects();

        self.pass
            .set_vertex_buffer(slot, objects.buffer(buffer).slice(offset..));
    }

    fn draw_indexed(&mut self, (indices, short): (&Buffer, bool), (first, end): (u32, u32), (base, count): (u32, u32)) {
        let format = if short {
            wgpu::IndexFormat::Uint16
        } else {
            wgpu::IndexFormat::Uint32
        };

        self.pass
            .set_index_buffer(self.memory.objects().buffer(indices).slice(..), format);
        self.pass.draw_indexed(first..end, 0, base..base + count);
    }

    fn draw(&mut self, (first, end): (u32, u32), count: u32) {
        self.pass.draw(first..end, 0..count);
    }

    fn stencil_reference(&mut self, reference: u32) {
        self.pass.set_stencil_reference(reference);
    }

    fn clear_stencil(&mut self) -> Result<(), String> {
        let (color, samples) = self.stencil.ok_or("a pass whose stencil is not cleared")?;

        self.pass
            .set_pipeline(&self.pipelines.stencil_clear(color, samples)?.pipeline);
        self.pass.set_stencil_reference(0);
        self.pass.draw(0..3, 0..1);
        self.bound = Default::default();

        Ok(())
    }

    fn scissor(&mut self, rect: Option<[u32; 4]>) {
        let [x, y, width, height] = crate::encode::scissor_within(rect, self.size);

        self.pass.set_scissor_rect(x, y, width, height);
    }
}

/// `group` made in `layout` once and kept by the memory: by its own uniforms; by its first object when its uniforms are
/// a slot of a buffer many groups share (a vector layer's tiles, each binding its tables: kept by one buffer, they would
/// push each other out of the few it keeps every frame); one of samplers and empty textures alone, by its layout. None
/// when a buffer it binds is gone
fn bind_group(
    (memory, pipelines): (&Memory, &WgpuPipelines),
    layout: &GroupLayout,
    group: &Group<'_>,
) -> Option<wgpu::BindGroup> {
    let first = group.objects.iter().flatten().next().copied();
    let owner = match (group.uniforms, group.offset) {
        (Some(_), Some(_)) if first.is_some() => first,
        (Some(uniforms), _) => Some(uniforms.object()),
        (None, _) => first,
    };

    match owner {
        Some(owner) => {
            let key = GroupKey {
                layout: layout.id,
                own: group.uniforms.map_or(u32::MAX, Buffer::id),
                owner,
                binds: group.objects,
                wrap: group.wrap,
            };

            memory.try_group(key, |objects| make_group((pipelines, objects), layout, group))
        }
        None => Some(
            layout
                .alone
                .get_or_init(|| {
                    make_group((pipelines, &memory.objects()), layout, group)
                        .unwrap_or_else(|| unreachable!("a group of samplers and empty textures binds no buffer"))
                })
                .clone(),
        ),
    }
}

/// The dynamic offset a group of `layout` is bound at: `offsets` when it reads its uniforms at one, else none
fn dynamic_offset<'o>(layout: &GroupLayout, offsets: &'o [u32; 1]) -> &'o [u32] {
    let dynamic = layout
        .bindings
        .first()
        .is_some_and(|(_, b)| matches!(b, Binding::Uniforms(_)));

    if dynamic { offsets } else { &[] }
}

/// A compute pass being recorded on wgpu: the pass, the memory its groups' objects are in, the pipelines (the empty
/// objects), the layouts of the groups the kernel set reads
pub struct WgpuCompute<'a, 'p> {
    pass: &'a mut wgpu::ComputePass<'p>,
    memory: &'a Memory,
    pipelines: &'a WgpuPipelines,
    groups: Rc<[Rc<GroupLayout>]>,
}

impl ComputePass<WgpuPipelines> for WgpuCompute<'_, '_> {
    fn set_kernel(&mut self, kernel: &Kernel) {
        self.pass.set_pipeline(&kernel.pipeline);
        self.groups = kernel.groups.clone();
    }

    /// Binds `group` in the layout the kernel set reads it in; a group the kernel does not read is not bound
    fn bind(&mut self, _module: &Module, index: u32, group: &Group<'_>) {
        let Some(layout) = self.groups.get(index as usize) else {
            return;
        };
        // A buffer it binds is gone: its dispatch fails wgpu's validation, which reports it
        let Some(made) = bind_group((self.memory, self.pipelines), layout, group) else {
            return;
        };
        let offsets = [group.offset.unwrap_or(0)];

        self.pass.set_bind_group(index, &made, dynamic_offset(layout, &offsets));
    }

    fn dispatch(&mut self, [x, y, z]: [u32; 3]) {
        self.pass.dispatch_workgroups(x, y, z);
    }
}

/// A pass into a target of the memory: its `colors` kept from before when `load` (a raster mask's pool), else cleared
/// transparent, kept after it when `keep`, else let go; its depth (and stencil, when its format has one) as `ops` say, cleared to 1 (the stencil to
/// 0 and let go); timed by `timestamps` when the frame is
fn target_pass<'e>(
    encoder: &'e mut wgpu::CommandEncoder,
    (colors, (load, keep)): (&[wgpu::TextureView], (bool, bool)),
    depth: Option<(&wgpu::TextureView, bool, crate::encode::DepthOps)>,
    timestamps: Option<wgpu::RenderPassTimestampWrites<'_>>,
) -> wgpu::RenderPass<'e> {
    let attachments: Vec<Option<wgpu::RenderPassColorAttachment>> = colors
        .iter()
        .map(|view| {
            Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: if load {
                        wgpu::LoadOp::Load
                    } else {
                        wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)
                    },
                    store: if keep {
                        wgpu::StoreOp::Store
                    } else {
                        wgpu::StoreOp::Discard
                    },
                },
            })
        })
        .collect();

    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("offscreen"),
        color_attachments: &attachments,
        depth_stencil_attachment: depth.map(|(view, stencil, ops)| wgpu::RenderPassDepthStencilAttachment {
            view,
            // Tested in the pass alone (what a later pass reads is in the colors), or kept for the next to load
            depth_ops: Some(wgpu::Operations {
                load: if ops.load {
                    wgpu::LoadOp::Load
                } else {
                    wgpu::LoadOp::Clear(1.0)
                },
                store: if ops.keep {
                    wgpu::StoreOp::Store
                } else {
                    wgpu::StoreOp::Discard
                },
            }),
            stencil_ops: stencil.then_some(wgpu::Operations {
                load: wgpu::LoadOp::Clear(0),
                store: wgpu::StoreOp::Discard,
            }),
        }),
        timestamp_writes: timestamps,
        ..Default::default()
    })
}

/// Commands on wgpu, their passes begun on an encoder: the frame's own (`Backend::begin`), or one lent (`E`)
pub struct WgpuCommands<'e, E = &'e mut wgpu::CommandEncoder> {
    pub(super) encoder: E,
    memory: &'e Memory,
    pipelines: &'e WgpuPipelines,
    timestamps: Option<wgpu::RenderPassTimestampWrites<'e>>,
    /// What the frame's own pass draws into; None for commands that are not a frame's
    pub(super) frame: Option<Frame<'e>>,
}

impl<'e> WgpuCommands<'e> {
    /// The passes of `encoder`, their targets in `memory`, their groups' layouts `pipelines`'
    pub fn new(encoder: &'e mut wgpu::CommandEncoder, (memory, pipelines): (&'e Memory, &'e WgpuPipelines)) -> Self {
        Self {
            encoder,
            memory,
            pipelines,
            timestamps: None,
            frame: None,
        }
    }
}

impl<'e> WgpuCommands<'e, wgpu::CommandEncoder> {
    /// Commands on an encoder of their own, a `frame`'s or not
    pub(super) const fn owned(
        encoder: wgpu::CommandEncoder,
        (memory, pipelines): (&'e Memory, &'e WgpuPipelines),
        frame: Option<Frame<'e>>,
    ) -> Self {
        Self {
            encoder,
            memory,
            pipelines,
            timestamps: None,
            frame,
        }
    }
}

/// What a frame's pass answers without one
const NOT_A_FRAME: &str = "commands that are not a frame's";

impl<E: BorrowMut<wgpu::CommandEncoder>> Commands<WgpuPipelines> for WgpuCommands<'_, E> {
    type Pass<'p> = WgpuPass<'p, 'static>;
    type Compute<'p> = WgpuCompute<'p, 'static>;

    fn pass<R>(
        &mut self,
        into: &PassInto<'_>,
        draw: impl for<'p> FnOnce(&mut WgpuPass<'p, 'static>) -> R,
    ) -> Result<R, String> {
        let gone = || "a pass's target gone".to_owned();
        let objects = self.memory.objects();
        let colors = into
            .colors
            .iter()
            .map(|&image| objects.layer_attachment(image, into.layer))
            .collect::<Option<Vec<_>>>()
            .ok_or_else(gone)?;
        // Its depth, and its stencil when its format has one
        let depth = match into.depth {
            Some((image, ops)) => {
                let view = objects.attachment(image).ok_or_else(gone)?;
                let stencil = objects.array(image).ok_or_else(gone)?.format().has_stencil_aspect();

                Some((view, stencil, ops))
            }
            None => None,
        };

        drop(objects);

        let size = colors
            .first()
            .or(depth.as_ref().map(|(view, ..)| view))
            .map_or((1, 1), |view| (view.texture().width(), view.texture().height()));
        let mut render = target_pass(
            BorrowMut::borrow_mut(&mut self.encoder),
            (&colors, (into.load, into.keep_colors)),
            depth.as_ref().map(|(view, stencil, ops)| (view, *stencil, *ops)),
            self.timestamps.take(),
        )
        .forget_lifetime();

        if let Some([x, y, width, height]) = into.viewport {
            render.set_viewport(x, y, width, height, 0.0, 1.0);
        }

        // One color over a depth with a stencil: two layers may mark it in turn
        let stencil = match (&colors[..], &depth) {
            ([color], Some((_, true, _))) => Some((color.texture().format(), 1)),
            _ => None,
        };
        let mut pass = WgpuPass::new(&mut render, stencil, (self.memory, self.pipelines), size);
        let drawn = draw(&mut pass);

        drop(pass);
        drop(render);
        // The composed pages' mipmaps, after the last's pass
        if !into.mips.is_empty() {
            for &image in into.colors {
                self.memory
                    .make_mips(BorrowMut::borrow_mut(&mut self.encoder), image, into.mips);
            }
        }

        Ok(drawn)
    }

    fn frame_pass<R>(
        &mut self,
        clear: Option<[f64; 4]>,
        timed: Option<TimedPart>,
        draw: impl for<'p> FnOnce(&mut WgpuPass<'p, 'static>) -> R,
    ) -> Result<R, String> {
        let frame = self.frame.as_mut().ok_or(NOT_A_FRAME)?;
        let mut render = frame.pass(BorrowMut::borrow_mut(&mut self.encoder), clear, timed)?;
        let mut pass = WgpuPass::new(
            &mut render,
            Some(frame.format_and_samples()),
            (self.memory, self.pipelines),
            frame.size(),
        );

        Ok(draw(&mut pass))
    }

    fn time_next(&mut self, part: TimedPart) {
        self.timestamps = self.frame.as_mut().and_then(|frame| frame.timestamps(part));
    }

    fn frame_into(&mut self, picture: &Image) -> Result<(), String> {
        let view = self.memory.objects().attachment(picture);

        self.frame
            .as_mut()
            .ok_or(NOT_A_FRAME)?
            .draw_into(view.ok_or("the frame's picture gone")?);

        Ok(())
    }

    fn output_pass<R>(&mut self, draw: impl for<'p> FnOnce(&mut WgpuPass<'p, 'static>) -> R) -> Result<R, String> {
        let frame = self.frame.as_ref().ok_or(NOT_A_FRAME)?;
        let output = std::slice::from_ref(frame.output());
        let encoder = BorrowMut::borrow_mut(&mut self.encoder);
        let mut render = target_pass(encoder, (output, (false, true)), None, self.timestamps.take()).forget_lifetime();
        let mut pass = WgpuPass::new(&mut render, None, (self.memory, self.pipelines), frame.size());

        Ok(draw(&mut pass))
    }

    fn compute<R>(&mut self, dispatch: impl for<'p> FnOnce(&mut WgpuCompute<'p, 'static>) -> R) -> Result<R, String> {
        let timestamps = self.timestamps.take().map(|t| wgpu::ComputePassTimestampWrites {
            query_set: t.query_set,
            beginning_of_pass_write_index: t.beginning_of_pass_write_index,
            end_of_pass_write_index: t.end_of_pass_write_index,
        });
        let encoder: &mut wgpu::CommandEncoder = BorrowMut::borrow_mut(&mut self.encoder);
        let mut compute = encoder
            .begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("dispatches"),
                timestamp_writes: timestamps,
            })
            .forget_lifetime();
        let mut pass = WgpuCompute {
            pass: &mut compute,
            memory: self.memory,
            pipelines: self.pipelines,
            groups: Rc::new([]),
        };

        Ok(dispatch(&mut pass))
    }
}
