//! The render pass's commands (`encode::RenderPass`) and the pipelines (`encode::Pipelines`) on wgpu. A module's groups'
//! layouts are read from its WGSL by naga (`reflect`), as Metal's backend reads its slots: its uniforms at binding 0 read
//! at the draw's offset (dynamic, as large as the module's structure), its other buffers, its textures of the kind it
//! declares (filterable when a linear sampler samples them), its samplers by their kind and name (compared, the nearest
//! texel for `isard_nearest`, else linear). Modules declaring the same group share its layout, so a group made once
//! (kept by the memory, `Memory::group`) is bound for each of them. A group's empty binding takes an empty texture of
//! its kind (`Defaults`).
//!
//! Systems level, wgpu's side: it knows no layer, no material and no pass of the frame.

use super::memory::{GroupKey, Memory, Objects, target_format};
use super::pipeline::{attributes, blend, buffer, compare, primitive, stencil};
use crate::encode::{Attachments, ColorFormat, Pipelines, RenderPass};
use crate::memory::{Buffer, Group};
use crate::pipeline::{Step, Vertices};
use std::cell::{OnceCell, RefCell};
use std::rc::Rc;

/// The format of the picking pass's target: a feature's number and its layer's ordinal (`ColorFormat::Pick`)
pub const PICK_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// The kind of a sampler, by what the module declares
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sampling {
    /// Linear, between the mipmaps of an image that has some
    Linear,
    /// Of the nearest texel (`isard_nearest`)
    Nearest,
    /// Compared, nearer or as near (`sampler_comparison`: a depth map's)
    Comparison,
}

/// What a group's binding holds, as the group is made from its description (`memory::Group`)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Binding {
    /// The group's uniforms (binding 0), `size` bytes read from the draw's offset
    Uniforms(u64),
    /// Another buffer of `kind`: the group's object of the binding, its uniforms at binding 0
    Buffer(wgpu::BufferBindingType),
    /// A texture of the binding's kind, the group's object or an empty one
    Texture(wgpu::TextureSampleType, wgpu::TextureViewDimension),
    /// A sampler of the backend's
    Sampler(Sampling),
}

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

/// A module's resources: each with its group, its binding and what it holds; which each entry point reads
struct Reflected {
    resources: Vec<(u32, u32, Binding)>,
    /// By entry point's name, whether it reads each resource
    uses: Vec<(String, Vec<bool>)>,
}

/// A step's pipeline and the layouts of the groups its entry points read, by group
pub struct Pipeline {
    pipeline: wgpu::RenderPipeline,
    groups: Rc<[Rc<GroupLayout>]>,
}

/// The pipelines on a device, the frame's colors of `frame`'s format; the groups' layouts made so far, and what a group
/// leaves empty is bound with
pub struct WgpuPipelines {
    device: wgpu::Device,
    frame: wgpu::TextureFormat,
    layouts: RefCell<Vec<(Vec<wgpu::BindGroupLayoutEntry>, Rc<GroupLayout>)>>,
    defaults: Defaults,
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
        }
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

impl Pipeline {
    /// wgpu's pipeline, for a pass written by hand (the relief's depth, until the ground is drawn from its list)
    #[must_use]
    pub const fn render(&self) -> &wgpu::RenderPipeline {
        &self.pipeline
    }
}

impl WgpuPipelines {
    /// The layouts of the groups `step`'s entry points read, by group up to the last they read: a module's entry
    /// points may declare the same binding differently, and a group no draw binds must not be in the pipeline's layout.
    /// A buffer they write is seen by the fragments alone (a vertex writes none)
    fn groups(&self, reflected: &Reflected, step: &Step) -> Result<Vec<Rc<GroupLayout>>, String> {
        let uses = |name: &str| {
            reflected
                .uses
                .iter()
                .find(|(n, _)| n == name)
                .map(|(_, used)| used)
                .ok_or_else(|| format!("no entry point {name}"))
        };
        let (vertex, fragment) = (uses(step.vertex)?, uses(step.fragment)?);
        let mut groups: Vec<Vec<(u32, Binding, wgpu::ShaderStages)>> = Vec::new();

        for (k, &(group, at, binding)) in reflected.resources.iter().enumerate() {
            let visibility = match (vertex[k], fragment[k]) {
                (false, false) => continue,
                _ if matches!(
                    binding,
                    Binding::Buffer(wgpu::BufferBindingType::Storage { read_only: false })
                ) =>
                {
                    wgpu::ShaderStages::FRAGMENT
                }
                _ => wgpu::ShaderStages::VERTEX_FRAGMENT,
            };
            let group = group as usize;

            if groups.len() <= group {
                groups.resize_with(group + 1, Vec::new);
            }
            groups[group].push((at, binding, visibility));
        }

        Ok(groups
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
            .collect())
    }
}

impl Pipelines for WgpuPipelines {
    type Module = Module;
    type Pipeline = Pipeline;

    fn module(&self, wgsl: &str, constants: &[(&str, f64)]) -> Result<Module, String> {
        Ok(Module {
            reflected: reflect(wgsl)?,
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
        let targets: Vec<Option<wgpu::ColorTargetState>> = attachments
            .colors
            .iter()
            .map(|color| {
                Some(wgpu::ColorTargetState {
                    format: match *color {
                        ColorFormat::Frame => self.frame,
                        ColorFormat::Pick => PICK_FORMAT,
                        ColorFormat::Target(format) => target_format(format),
                    },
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
            depth_stencil: attachments.depth.map(|format| wgpu::DepthStencilState {
                format: target_format(format),
                depth_write_enabled: Some(step.depth_write),
                depth_compare: Some(compare(step.compare)),
                stencil: stencil(step.stencil),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: attachments.samples,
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
}

/// The resources of `wgsl` and which each entry point reads
///
/// # Errors
///
/// A module naga does not parse, or a binding of a kind no group binds (a storage texture)
fn reflect(wgsl: &str) -> Result<Reflected, String> {
    let module = naga::front::wgsl::parse_str(wgsl).map_err(|e| e.emit_to_string(wgsl))?;
    // Which textures a sampler samples: its filtering asks them filterable
    let info = naga::valid::Validator::new(naga::valid::ValidationFlags::empty(), naga::valid::Capabilities::all())
        .validate(&module)
        .map_err(|e| e.emit_to_string(wgsl))?;
    let sampled: Vec<(naga::Handle<naga::GlobalVariable>, naga::Handle<naga::GlobalVariable>)> =
        (0..module.entry_points.len())
            .flat_map(|i| {
                info.get_entry_point(i)
                    .sampling_set
                    .iter()
                    .map(|key| (key.image, key.sampler))
            })
            .collect();
    let sampling = |name: Option<&str>, comparison: bool| match (comparison, name) {
        (true, _) => Sampling::Comparison,
        (false, Some("isard_nearest")) => Sampling::Nearest,
        (false, _) => Sampling::Linear,
    };
    let mut resources = Vec::new();
    let mut handles = Vec::new();

    for (handle, global) in module.global_variables.iter() {
        let Some(at) = global.binding else {
            continue;
        };
        let binding = match (&module.types[global.ty].inner, global.space) {
            (naga::TypeInner::Sampler { comparison }, _) => {
                Binding::Sampler(sampling(global.name.as_deref(), *comparison))
            }
            (naga::TypeInner::Image { dim, arrayed, class }, _) => {
                let filtered = sampled.iter().any(|&(image, sampler)| {
                    let sampler_variable = &module.global_variables[sampler];

                    image == handle
                        && matches!(
                            module.types[sampler_variable.ty].inner,
                            naga::TypeInner::Sampler { comparison: false }
                        )
                        && sampling(sampler_variable.name.as_deref(), false) == Sampling::Linear
                });

                Binding::Texture(sample_type(*class, filtered)?, dimension(*dim, *arrayed))
            }
            (inner, naga::AddressSpace::Uniform) if at.binding == 0 => {
                Binding::Uniforms(u64::from(inner.size(module.to_ctx())))
            }
            (_, naga::AddressSpace::Storage { access }) => Binding::Buffer(wgpu::BufferBindingType::Storage {
                read_only: !access.contains(naga::StorageAccess::STORE),
            }),
            _ => Binding::Buffer(wgpu::BufferBindingType::Uniform),
        };
        resources.push((at.group, at.binding, binding));
        handles.push(handle);
    }

    let uses = module
        .entry_points
        .iter()
        .enumerate()
        .map(|(i, entry)| {
            let info = info.get_entry_point(i);

            (
                entry.name.clone(),
                handles.iter().map(|&handle| !info[handle].is_empty()).collect(),
            )
        })
        .collect();

    Ok(Reflected { resources, uses })
}

/// The sample type of a texture of `class`, filterable when `filtered`
fn sample_type(class: naga::ImageClass, filtered: bool) -> Result<wgpu::TextureSampleType, String> {
    Ok(match class {
        naga::ImageClass::Sampled { kind, .. } => match kind {
            naga::ScalarKind::Uint => wgpu::TextureSampleType::Uint,
            naga::ScalarKind::Sint => wgpu::TextureSampleType::Sint,
            _ => wgpu::TextureSampleType::Float { filterable: filtered },
        },
        naga::ImageClass::Depth { .. } => wgpu::TextureSampleType::Depth,
        naga::ImageClass::Storage { .. } | naga::ImageClass::External => {
            return Err("a storage or external texture in a render module".to_owned());
        }
    })
}

/// The view dimension of a texture of `dim`, an array of them when `arrayed`
const fn dimension(dim: naga::ImageDimension, arrayed: bool) -> wgpu::TextureViewDimension {
    match (dim, arrayed) {
        (naga::ImageDimension::D1, _) => wgpu::TextureViewDimension::D1,
        (naga::ImageDimension::D2, false) => wgpu::TextureViewDimension::D2,
        (naga::ImageDimension::D2, true) => wgpu::TextureViewDimension::D2Array,
        (naga::ImageDimension::D3, _) => wgpu::TextureViewDimension::D3,
        (naga::ImageDimension::Cube, false) => wgpu::TextureViewDimension::Cube,
        (naga::ImageDimension::Cube, true) => wgpu::TextureViewDimension::CubeArray,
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
        Binding::Buffer(ty) => wgpu::BindingType::Buffer {
            ty,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        Binding::Texture(sample_type, view_dimension) => wgpu::BindingType::Texture {
            sample_type,
            view_dimension,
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

/// What a group leaves empty is bound with: the samplers (the groups bind none) and an empty texture of each kind,
/// made the first time one is asked
struct Defaults {
    linear: wgpu::Sampler,
    nearest: wgpu::Sampler,
    compare: wgpu::Sampler,
    textures: RefCell<Vec<((wgpu::TextureSampleType, wgpu::TextureViewDimension), wgpu::TextureView)>>,
}

impl Defaults {
    fn new(device: &wgpu::Device) -> Self {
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
            linear: sampler("linear", wgpu::FilterMode::Linear, wgpu::MipmapFilterMode::Linear, None),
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

    const fn sampler(&self, sampling: Sampling) -> &wgpu::Sampler {
        match sampling {
            Sampling::Linear => &self.linear,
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
            Binding::Texture(kind, dimension) => Some(
                object(at)
                    .and_then(|o| objects.view(o).cloned())
                    .unwrap_or_else(|| pipelines.defaults.texture(&pipelines.device, (kind, dimension))),
            ),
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
                Binding::Buffer(_) if at == 0 => objects.buffer(group.uniforms?).as_entire_binding(),
                Binding::Buffer(_) => objects.buffer_of(object(at)?)?.as_entire_binding(),
                Binding::Texture(..) => wgpu::BindingResource::TextureView(texture.as_ref()?),
                Binding::Sampler(sampling) => wgpu::BindingResource::Sampler(pipelines.defaults.sampler(sampling)),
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

/// A render pass being recorded on wgpu: the pass, what clears its stencil when a layer counts in it (a triangle over
/// it drawing 0: the frame's samples kept), the memory its groups' objects are in, the pipelines (the empty objects),
/// its size (the scissor's); the groups bound under the pipeline set, not bound again while they stay the same (the
/// tiles of a vector style share their sublayer's)
pub struct WgpuPass<'a, 'p> {
    pass: &'a mut wgpu::RenderPass<'p>,
    clear: Option<&'a wgpu::RenderPipeline>,
    memory: &'a Memory,
    pipelines: &'a WgpuPipelines,
    size: (u32, u32),
    /// The layouts of the groups the pipeline set reads
    groups: Rc<[Rc<GroupLayout>]>,
    bound: [Option<(wgpu::BindGroup, u32)>; 4],
}

impl<'a, 'p> WgpuPass<'a, 'p> {
    /// `pass` of `size`, its stencil cleared by drawing `clear` over it when a layer asks it clear (none: a pass whose
    /// layers never do)
    pub fn new(
        pass: &'a mut wgpu::RenderPass<'p>,
        clear: Option<&'a wgpu::RenderPipeline>,
        (memory, pipelines): (&'a Memory, &'a WgpuPipelines),
        size: (u32, u32),
    ) -> Self {
        Self {
            pass,
            clear,
            memory,
            pipelines,
            size,
            groups: Rc::new([]),
            bound: Default::default(),
        }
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
        // Kept by its uniforms, else by its first object; one of samplers and empty textures alone, by its layout
        let owner = group
            .uniforms
            .map(Buffer::object)
            .or_else(|| group.objects.iter().flatten().next().copied());
        let made = match owner {
            Some(owner) => {
                let key = GroupKey {
                    kind: "reflected",
                    layout: layout.id,
                    own: group.uniforms.map_or(u32::MAX, Buffer::id),
                    owner,
                    binds: group.objects,
                };
                let Some(made) = self
                    .memory
                    .try_group(key, |objects| make_group((self.pipelines, objects), layout, group))
                else {
                    // A buffer it binds is gone: its draws fail wgpu's validation, which reports it
                    return;
                };

                made
            }
            None => layout
                .alone
                .get_or_init(|| {
                    make_group((self.pipelines, &self.memory.objects()), layout, group)
                        .unwrap_or_else(|| unreachable!("a group of samplers and empty textures binds no buffer"))
                })
                .clone(),
        };
        let offset = group.offset.unwrap_or(0);
        let dynamic = layout
            .bindings
            .first()
            .is_some_and(|(_, b)| matches!(b, Binding::Uniforms(_)));
        let last = &mut self.bound[index as usize];

        let offsets = [offset];

        if last.as_ref().is_none_or(|(g, o)| *g != made || *o != offset) {
            self.pass
                .set_bind_group(index, &made, if dynamic { &offsets[..] } else { &[] });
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
        let clear = self.clear.ok_or("a pass whose stencil is not cleared")?;

        self.pass.set_pipeline(clear);
        self.pass.set_stencil_reference(0);
        self.pass.draw(0..3, 0..1);
        self.bound = Default::default();

        Ok(())
    }

    fn scissor(&mut self, columns: Option<[f32; 2]>) {
        let (width, height) = self.size;
        let [from, to] = columns.map_or([0, width], |[from, to]| {
            let from = (from.max(0.0) as u32).min(width);

            [from, (to.max(0.0) as u32).clamp(from, width)]
        });

        self.pass.set_scissor_rect(from, 0, to - from, height);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_module_s_groups_are_read_from_its_wgsl() {
        let reflected = reflect(
            "struct View { m: mat4x4<f32>, k: vec4<f32> }
            @group(0) @binding(0) var<uniform> view: View;
            @group(1) @binding(1) var pool: texture_2d_array<f32>;
            @group(1) @binding(2) var table: texture_2d<u32>;
            @group(1) @binding(3) var heights: texture_2d<f32>;
            @group(1) @binding(4) var linear: sampler;
            @group(2) @binding(1) var isard_nearest: sampler;
            @vertex fn vertex() -> @builtin(position) vec4<f32> {
                return view.k + vec4<f32>(textureLoad(heights, vec2<u32>(0u), 0).x + f32(textureLoad(table, vec2<u32>(0u), 0).x));
            }
            @fragment fn fragment() -> @location(0) vec4<f32> {
                return textureSample(pool, linear, vec2<f32>(0.5), 0);
            }",
        )
        .unwrap();
        let float = |filterable| wgpu::TextureSampleType::Float { filterable };

        assert_eq!(
            reflected.resources,
            [
                (0, 0, Binding::Uniforms(80)),
                (1, 1, Binding::Texture(float(true), wgpu::TextureViewDimension::D2Array)),
                (
                    1,
                    2,
                    Binding::Texture(wgpu::TextureSampleType::Uint, wgpu::TextureViewDimension::D2)
                ),
                (1, 3, Binding::Texture(float(false), wgpu::TextureViewDimension::D2)),
                (1, 4, Binding::Sampler(Sampling::Linear)),
                (2, 1, Binding::Sampler(Sampling::Nearest)),
            ]
        );
        // The vertex reads the view and two tables, the fragment the pool and its sampler; none the nearest sampler
        assert_eq!(
            reflected.uses[0],
            ("vertex".to_owned(), vec![true, false, true, true, false, false])
        );
        assert_eq!(
            reflected.uses[1],
            ("fragment".to_owned(), vec![false, true, false, false, true, false])
        );
    }
}
