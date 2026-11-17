//! Points on the GPU: the vertices of `pointcloud::points` (position around an anchor, color and class, intensity,
//! returns; `STRIDE` bytes each) drawn as quads, an instance each (`points.wgsl`): colored by their RGB, their class
//! (a palette, which also hides classes), their altitude or their intensity (a ramp), sized in pixels or by the spacing
//! of their level, square or round. Eye-Dome Lighting (EDL, `edl.wgsl`) shades them by the depth of their neighbours
//! on screen: the points are drawn into targets of their own before the frame's pass (`Layer::offscreen`), then laid
//! over the frame with their depth, still hidden by the relief and the buildings.
//!
//! - `copc`: the COPC layer (its octree, its requests, its nodes on the GPU)

pub mod copc;

use crate::render::layers::tiles3d::gpu::GpuPoints;
use crate::render::{Shared, layers::features, shared::view};
use glam::{DMat4, DVec3};
use isard_core::style::RAMP_TEXELS;
use pointcloud::points::{COLOR, INTENSITY, STRIDE};
pub use pointcloud::stream::ColorBy;
use std::rc::Rc;

/// Bytes between the slots of the nodes' uniforms (WebGPU's offset alignment)
const SLOT: usize = 256;
/// The format of the EDL's depth buffer, and of its targets: the points' color, their depth packed in 24 bits
const EDL_DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const EDL_TARGET: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
/// A point's attributes: its position, its color and class, its intensity and returns (a 3D Tiles point's: its normal,
/// and whether it has one); the point clouds' and the 3D Tiles'
pub(crate) const POINT: [wgpu::VertexAttribute; 3] = [
    wgpu::VertexAttribute {
        format: wgpu::VertexFormat::Float32x3,
        offset: 0,
        shader_location: 0,
    },
    wgpu::VertexAttribute {
        format: wgpu::VertexFormat::Unorm8x4,
        offset: COLOR as u64,
        shader_location: 1,
    },
    wgpu::VertexAttribute {
        format: wgpu::VertexFormat::Uint16x2,
        offset: INTENSITY as u64,
        shader_location: 2,
    },
];

/// How the points of a draw look
#[derive(Clone, Copy, Debug)]
pub struct Look {
    /// The attribute the color comes from
    pub color_by: ColorBy,
    /// CSS pixels: the size, or the smallest with `adaptive`
    pub size: f64,
    /// CSS pixels: the largest with `adaptive`
    pub max_size: f64,
    /// Sizes following the spacing of the points (from `size` to `max_size`), else fixed at `size`
    pub adaptive: bool,
    /// Discs rather than squares
    pub round: bool,
    /// The range of the altitudes (elevation) or intensities mapped onto the ramp
    pub range: [f64; 2],
}

/// One node of points to draw: the matrix of its anchor, the vertical there (ECEF axes), the altitude of the anchor,
/// and the spacing of its points in pixels at a unit of distance (0: fixed size)
pub struct Draw {
    /// Model-view-projection of the anchor's local frame (relative to the camera)
    pub matrix: DMat4,
    /// The anchor's frame in the view's local frame (the clipping volume's)
    pub local: DMat4,
    pub up: DVec3,
    pub base: f64,
    pub spacing: f64,
    /// The handle of its first point in the picking pass
    pub first: u32,
}

/// A node's uniforms (`points.wgsl`'s `Node`)
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct NodeUniforms {
    matrix: [f32; 16],
    local: [f32; 16],
    up: [f32; 4],
    spacing: [f32; 4],
}

/// The look's uniforms (`points.wgsl`'s `Look`)
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct LookUniforms {
    size: [f32; 4],
    range: [f32; 4],
    viewport: [f32; 4],
}

/// The pipelines of the engine's point clouds, made with the first: into the frame, into the EDL's targets, the EDL
/// laid over the frame
pub struct Pipelines {
    /// Group 1: a node's uniforms (a dynamic offset), the look's, the palette, the ramp, the sampler
    layout: wgpu::BindGroupLayout,
    /// The EDL's group (0): its uniforms, the points' color and depth
    edl_layout: wgpu::BindGroupLayout,
    frame: wgpu::RenderPipeline,
    into_edl: wgpu::RenderPipeline,
    edl: wgpu::RenderPipeline,
    /// The picking pass's
    pick: wgpu::RenderPipeline,
}

impl Pipelines {
    fn new(device: &wgpu::Device, shared: &Shared) -> Self {
        let (layout, edl_layout) = group_layouts(device);
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("points"),
            source: wgpu::ShaderSource::Wgsl(format!("{}\n{}", view::WGSL, include_str!("points/points.wgsl")).into()),
        });
        let points_layout = shared.pipeline_layout(device, "points", &[&layout]);
        let depth = |format| wgpu::DepthStencilState {
            format,
            depth_write_enabled: Some(true),
            depth_compare: Some(wgpu::CompareFunction::LessEqual),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        };
        let points = |fragment, targets: &[Option<wgpu::ColorTargetState>], (depth_format, samples)| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("points"),
                layout: Some(&points_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vertex"),
                    // The clipping box tested by each point (it moves the points it cuts away, no `discard`: always on)
                    compilation_options: wgpu::PipelineCompilationOptions {
                        constants: &[crate::render::clip_constant(true)],
                        ..Default::default()
                    },
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: STRIDE as u64,
                        step_mode: wgpu::VertexStepMode::Instance,
                        attributes: &POINT,
                    })],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(fragment),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    targets,
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleStrip,
                    ..Default::default()
                },
                depth_stencil: Some(depth(depth_format)),
                multisample: crate::render::multisample(samples),
                multiview_mask: None,
                cache: None,
            })
        };
        let edl_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("edl"),
            source: wgpu::ShaderSource::Wgsl(format!("{}\n{}", view::COMMON, include_str!("points/edl.wgsl")).into()),
        });
        let edl_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("edl"),
            bind_group_layouts: &[Some(&edl_layout)],
            immediate_size: 0,
        });
        // Over the frame, opaque, its depth tested and written
        let edl = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("edl"),
            layout: Some(&edl_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &edl_module,
                entry_point: Some("vertex_screen"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &edl_module,
                entry_point: Some("fragment_edl"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(shared.format.into())],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(depth(crate::gpu::DEPTH)),
            multisample: crate::render::multisample(shared.samples),
            multiview_mask: None,
            cache: None,
        });

        Self {
            frame: points(
                "fragment",
                &[Some(shared.format.into())],
                (crate::gpu::DEPTH, shared.samples),
            ),
            into_edl: points(
                "fragment_into_edl",
                &[Some(EDL_TARGET.into()), Some(EDL_TARGET.into())],
                (EDL_DEPTH, 1),
            ),
            pick: points(
                "fragment_pick",
                &[Some(crate::render::PICK_FORMAT.into())],
                (crate::gpu::DEPTH, 1),
            ),
            edl,
            layout,
            edl_layout,
        }
    }

    /// The pipelines of the engine's point clouds, made with the first
    pub fn of(device: &wgpu::Device, shared: &Shared) -> Rc<Self> {
        shared.points.get_or_init(|| Rc::new(Self::new(device, shared))).clone()
    }
}

/// The layouts of the points' group (1: a node's uniforms with a dynamic offset, the look's, the palette, the ramp, the
/// sampler) and of the EDL's (0: its uniforms, the points' color and depth)
fn group_layouts(device: &wgpu::Device) -> (wgpu::BindGroupLayout, wgpu::BindGroupLayout) {
    let entry = |binding, visibility, ty| wgpu::BindGroupLayoutEntry {
        binding,
        visibility,
        ty,
        count: None,
    };
    let uniform = |dynamic| wgpu::BindingType::Buffer {
        ty: wgpu::BufferBindingType::Uniform,
        has_dynamic_offset: dynamic,
        min_binding_size: None,
    };
    let texture = |sample_type| wgpu::BindingType::Texture {
        sample_type,
        view_dimension: wgpu::TextureViewDimension::D2,
        multisampled: false,
    };
    let both = wgpu::ShaderStages::VERTEX_FRAGMENT;
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("points"),
        entries: &[
            entry(0, both, uniform(true)),
            entry(1, both, uniform(false)),
            entry(2, both, texture(wgpu::TextureSampleType::Float { filterable: false })),
            entry(3, both, texture(wgpu::TextureSampleType::Float { filterable: true })),
            entry(4, both, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)),
        ],
    });
    let fragment = wgpu::ShaderStages::FRAGMENT;
    let edl_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("edl"),
        entries: &[
            entry(0, fragment, uniform(false)),
            entry(
                1,
                fragment,
                texture(wgpu::TextureSampleType::Float { filterable: false }),
            ),
            entry(
                2,
                fragment,
                texture(wgpu::TextureSampleType::Float { filterable: false }),
            ),
        ],
    });

    (layout, edl_layout)
}

/// The EDL's targets at the canvas's size (the points' color and depth, its depth buffer) and its group (0)
struct EdlTargets {
    color: wgpu::TextureView,
    depth: wgpu::TextureView,
    buffer: wgpu::TextureView,
    group: wgpu::BindGroup,
    size: (u32, u32),
}

/// A layer's points: its palette and ramp, its uniforms (the look's, a slot a node) and their group, the nodes drawn
/// this frame, its EDL's targets when the style asks for EDL
pub struct PointDraws {
    pipelines: Rc<Pipelines>,
    palette: wgpu::Texture,
    ramp: wgpu::Texture,
    look: wgpu::Buffer,
    nodes: Option<(wgpu::Buffer, wgpu::BindGroup)>,
    bytes: Vec<u8>,
    /// Nodes drawn this frame
    count: usize,
    edl_uniforms: wgpu::Buffer,
    edl: Option<EdlTargets>,
    /// EDL this frame
    edl_on: bool,
}

impl PointDraws {
    /// Every class shown in grey, a grey ramp, until the layer's style is set
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, shared: &Shared) -> Self {
        let texture = |label, width| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width,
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
        };
        let buffer = |label, size| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let made = Self {
            pipelines: Pipelines::of(device, shared),
            palette: texture("palette", 256),
            ramp: features::ramp_texture(device, "points ramp"),
            look: buffer("points look", size_of::<LookUniforms>() as u64),
            nodes: None,
            bytes: Vec::new(),
            count: 0,
            edl_uniforms: buffer("edl", 16),
            edl: None,
            edl_on: false,
        };

        made.set_palette(queue, &[[200, 200, 200, 255]; 256].concat());
        made.set_ramp(
            queue,
            &(0..RAMP_TEXELS)
                .flat_map(|i| [i as u8, i as u8, i as u8, 255])
                .collect::<Vec<u8>>(),
        );

        made
    }

    /// The colors of the 256 classes (RGBA, alpha 0 hides the class)
    pub fn set_palette(&self, queue: &wgpu::Queue, rgba: &[u8]) {
        write_row(queue, &self.palette, rgba);
    }

    /// The ramp of the altitudes (`RAMP_TEXELS` RGBA texels)
    pub fn set_ramp(&self, queue: &wgpu::Queue, rgba: &[u8]) {
        write_row(queue, &self.ramp, rgba);
    }

    /// Writes the frame's draws (their uniforms, a slot each), the look; `edl`: its strength and radius (device
    /// pixels) when the style asks for it, its targets made at the canvas's size
    pub fn prepare(&mut self, frame: &crate::layer::Frame, look: &Look, draws: &[Draw], edl: Option<(f64, f64)>) {
        let (device, queue) = (frame.device, frame.queue);
        let ratio = frame.pixel_ratio;
        let viewport = (frame.camera.width * ratio, frame.camera.height * ratio);
        let [lo, hi] = look.range;
        let hi = if hi > lo { hi } else { lo + 1.0 };

        queue.write_buffer(
            &self.look,
            0,
            bytemuck::bytes_of(&LookUniforms {
                size: [
                    (look.size * ratio) as f32,
                    (look.max_size.max(look.size) * ratio) as f32,
                    look.color_by as u32 as f32,
                    1.0,
                ],
                range: [
                    lo as f32,
                    hi as f32,
                    if look.round { 1.0 } else { 0.0 },
                    (viewport.0 / 2.0) as f32,
                ],
                viewport: [(viewport.1 / 2.0) as f32, 0.0, 0.0, 0.0],
            }),
        );
        self.bytes.clear();
        for draw in draws {
            let spacing = if look.adaptive { draw.spacing * ratio } else { 0.0 };
            let uniforms = NodeUniforms {
                matrix: crate::render::clip_matrix(&draw.matrix),
                local: draw.local.as_mat4().to_cols_array(),
                up: [draw.up.x as f32, draw.up.y as f32, draw.up.z as f32, draw.base as f32],
                spacing: [spacing as f32, draw.first as f32, 0.0, 0.0],
            };

            self.bytes.extend_from_slice(bytemuck::bytes_of(&uniforms));
            self.bytes.resize(self.bytes.len().next_multiple_of(SLOT), 0);
        }

        self.count = draws.len();
        self.write_nodes(device, queue);

        self.edl_on = edl.is_some() && self.count > 0;
        if let Some((strength, radius)) = edl {
            let view = frame.view;

            queue.write_buffer(
                &self.edl_uniforms,
                0,
                bytemuck::cast_slice(&[view.near as f32, view.far as f32, strength as f32, radius as f32]),
            );

            let size = (viewport.0.round().max(1.0) as u32, viewport.1.round().max(1.0) as u32);

            if self.edl.as_ref().is_none_or(|t| t.size != size) {
                self.edl = Some(self.edl_targets(device, size));
            }
        }
    }

    /// The nodes' uniforms written, their buffer and group made again when they outgrow it
    fn write_nodes(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        let size = self.bytes.len().max(SLOT) as u64;

        if self.nodes.as_ref().is_none_or(|(b, _)| b.size() < size) {
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("points nodes"),
                size: size.next_power_of_two(),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let view = |t: &wgpu::Texture| t.create_view(&wgpu::TextureViewDescriptor::default());
            let (palette, ramp) = (view(&self.palette), view(&self.ramp));
            let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("points"),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            });
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("points"),
                layout: &self.pipelines.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: &buffer,
                            offset: 0,
                            size: wgpu::BufferSize::new(size_of::<NodeUniforms>() as u64),
                        }),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: self.look.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(&palette),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(&ramp),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: wgpu::BindingResource::Sampler(&sampler),
                    },
                ],
            });

            self.nodes = Some((buffer, group));
        }
        if let Some((buffer, _)) = &self.nodes
            && !self.bytes.is_empty()
        {
            queue.write_buffer(buffer, 0, &self.bytes);
        }
    }

    /// The EDL's targets at `size` and their group
    fn edl_targets(&self, device: &wgpu::Device, size: (u32, u32)) -> EdlTargets {
        let target = |label, format, usage| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d {
                        width: size.0,
                        height: size.1,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage,
                    view_formats: &[],
                })
                .create_view(&wgpu::TextureViewDescriptor::default())
        };
        let read = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING;
        let (color, depth, buffer) = (
            target("edl color", EDL_TARGET, read),
            target("edl depth", EDL_TARGET, read),
            target("edl depth buffer", EDL_DEPTH, wgpu::TextureUsages::RENDER_ATTACHMENT),
        );
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("edl"),
            layout: &self.pipelines.edl_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.edl_uniforms.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&color),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&depth),
                },
            ],
        });

        EdlTargets {
            color,
            depth,
            buffer,
            group,
            size,
        }
    }

    /// Records the nodes' points (`points`, in the order of the draws prepared)
    fn record<'a>(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        view_group: &wgpu::BindGroup,
        points: impl Iterator<Item = &'a GpuPoints>,
    ) {
        let Some((_, group)) = &self.nodes else {
            return;
        };

        pass.set_bind_group(0, view_group, &[]);
        for (k, node) in points.take(self.count).enumerate() {
            pass.set_bind_group(1, group, &[(k * SLOT) as u32]);
            pass.set_vertex_buffer(0, node.buffer.slice(..));
            pass.draw(0..4, 0..node.count);
        }
    }

    /// With EDL, the points drawn into its targets, before the frame's pass
    pub fn offscreen<'a>(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        encode: &crate::layer::Encode,
        times: &mut crate::layer::PassTimes<'_, '_>,
        points: impl Iterator<Item = &'a GpuPoints>,
    ) {
        let Some(targets) = self.edl.as_ref().filter(|_| self.edl_on) else {
            return;
        };
        let cleared = |view| {
            Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })
        };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("edl"),
            color_attachments: &[cleared(&targets.color), cleared(&targets.depth)],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &targets.buffer,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: times.render(),
            ..Default::default()
        });

        pass.set_pipeline(&self.pipelines.into_edl);
        self.record(&mut pass, encode.view_group, points);
    }

    /// Into the picking pass: each point its handle (`Draw::first` and its rank in its node)
    pub fn encode_pick<'a>(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        encode: &crate::layer::Encode,
        points: impl Iterator<Item = &'a GpuPoints>,
    ) {
        pass.set_pipeline(&self.pipelines.pick);
        self.record(pass, encode.view_group, points);
    }

    /// Into the frame's pass: the EDL laid over it, or the points themselves
    pub fn encode<'a>(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        encode: &crate::layer::Encode,
        points: impl Iterator<Item = &'a GpuPoints>,
    ) {
        if let Some(targets) = self.edl.as_ref().filter(|_| self.edl_on) {
            pass.set_pipeline(&self.pipelines.edl);
            pass.set_bind_group(0, &targets.group, &[]);
            pass.draw(0..3, 0..1);

            return;
        }
        pass.set_pipeline(&self.pipelines.frame);
        self.record(pass, encode.view_group, points);
    }
}

/// Writes a row of RGBA texels (no more than the texture holds)
fn write_row(queue: &wgpu::Queue, texture: &wgpu::Texture, rgba: &[u8]) {
    let width = texture.width();
    let Some(rgba) = rgba.get(..width as usize * 4) else {
        return;
    };

    queue.write_texture(
        texture.as_image_copy(),
        rgba,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(width * 4),
            rows_per_image: None,
        },
        wgpu::Extent3d {
            width,
            height: 1,
            depth_or_array_layers: 1,
        },
    );
}
