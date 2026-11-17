//! Viewshed: what can be seen from points (`setViewshed`). The solid scene is drawn from each observer into the six
//! faces of a cube of depths (six layers of a texture, each with its face's view, the depths in colors), as for the
//! shadows of a point light; the camera's depth of the solid scene (`scene::SceneDepth`) is the other side. A pass over
//! the screen puts each pixel back in the local frame and compares its distance to the observer with the cube's: nearer
//! or as near, it is seen. Each observer's comparison goes into an accumulation target by maximum (how much of a pixel
//! lies within one's reach, how much is seen by one); at the end of the frame, over everything, a pass tints the frame
//! from it, and the cones' outline is drawn over the frame's depth.
//!
//! The scene drawn from an observer is the one the frame selected: tiles out of the camera's view are not there to
//! hide anything. Observers, cones and outlines: `isard_core::analysis::viewshed`

use crate::engine::Engine;
use crate::engine::analysis::sights::Sights;
use crate::engine::media::projectors::Projectors;
use crate::engine::timing::{FrameParts, Part};
use crate::layer::Encode;
use glam::DVec3;
use isard_core::analysis::viewshed::{Eye, OBSERVERS, Reach, Settings, relief_tiles};
use isard_core::view::camera::View;
use isard_core::view::cube::face_view;
use isard_core::view::tiles::TileId;
use wasm_bindgen::prelude::*;

/// Pixels of a side of a face of the cube
const CUBE: u32 = 1024;
/// Bytes between the observers' uniforms (`CompareUniforms`, dynamic offsets)
const SLOT: u64 = 768;
/// The accumulation's format: red seen, green within reach
const ACCUMULATION: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// An observer's comparison's uniforms (`compare.wgsl`'s `Compare`)
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct CompareUniforms {
    inverse: [f32; 16],
    faces: [[f32; 16]; 6],
    observer: [f32; 4],
    range: [f32; 4],
    axes: [[f32; 4]; 3],
    cone: [f32; 4],
    size: [f32; 4],
    plane: [f32; 4],
}

/// The tint's uniforms (`tint.wgsl`'s `Tint`)
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct TintUniforms {
    visible: [f32; 4],
    hidden: [f32; 4],
}

/// The outline's uniforms (`outline.wgsl`'s `Outline`)
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(in crate::engine) struct OutlineUniforms {
    pub(in crate::engine) matrix: [f32; 16],
    pub(in crate::engine) color: [f32; 4],
    pub(in crate::engine) size: [f32; 4],
}

/// The cube: its six layers of depths in colors to draw into, all of them to compare with, and the depth buffer
/// each face is drawn with in turn
struct Cube {
    layers: Vec<wgpu::TextureView>,
    read: wgpu::TextureView,
    depth: wgpu::TextureView,
}

/// The pipelines and their layouts, the cube, the buffers; the frame's targets and groups
pub(in crate::engine) struct Viewshed {
    settings: Settings,
    compare: (wgpu::RenderPipeline, wgpu::BindGroupLayout),
    tint: (wgpu::RenderPipeline, wgpu::BindGroupLayout),
    /// The coverage volume's haze over the frame (the tint's group)
    volume: wgpu::RenderPipeline,
    /// [faint behind the scene, solid], their group
    outline: ([wgpu::RenderPipeline; 2], wgpu::BindGroup),
    cube: Cube,
    uniforms: (wgpu::Buffer, wgpu::Buffer, wgpu::Buffer),
    /// The faces' views' groups, six an observer
    views: Vec<(wgpu::Buffer, wgpu::BindGroup)>,
    /// This frame: the observers' faces' views
    faces: Vec<[View; 6]>,
    /// The accumulation at the canvas's size, and the tint's group reading it
    accumulation: Option<((u32, u32), wgpu::TextureView, wgpu::BindGroup)>,
    /// The comparison's group, and the camera's depth it reads
    group: Option<(wgpu::TextureView, wgpu::BindGroup)>,
    /// The outline's bands this frame, and their vertices
    bands: Option<(wgpu::Buffer, u32)>,
}

/// A screen pass's pipeline: `fragment` of `module` over a triangle covering the screen, into `target`
pub(in crate::engine) fn screen_pipeline(
    device: &wgpu::Device,
    (module, fragment): (&wgpu::ShaderModule, &str),
    layout: &wgpu::BindGroupLayout,
    target: wgpu::ColorTargetState,
    (depth_stencil, multisample): (Option<wgpu::DepthStencilState>, wgpu::MultisampleState),
) -> wgpu::RenderPipeline {
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("viewshed"),
        bind_group_layouts: &[Some(layout)],
        immediate_size: 0,
    });

    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("viewshed"),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module,
            entry_point: Some("vertex_screen"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[],
        },
        fragment: Some(wgpu::FragmentState {
            module,
            entry_point: Some(fragment),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(target)],
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil,
        multisample,
        multiview_mask: None,
        cache: None,
    })
}

/// A bind group layout entry of a texture read by the fragment stage, of `sample_type`
pub(in crate::engine) fn texture_entry(
    binding: u32,
    sample_type: wgpu::TextureSampleType,
    dimension: wgpu::TextureViewDimension,
) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type,
            view_dimension: dimension,
            multisampled: false,
        },
        count: None,
    }
}

/// A bind group layout entry of a uniform buffer, with a dynamic offset or not
pub(in crate::engine) fn uniform_entry(
    binding: u32,
    visibility: wgpu::ShaderStages,
    dynamic: bool,
) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: dynamic,
            min_binding_size: None,
        },
        count: None,
    }
}

/// A module of `screen.wgsl` and one of the passes
pub(in crate::engine) fn module(device: &wgpu::Device, label: &str, source: &str) -> wgpu::ShaderModule {
    device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(label),
        source: wgpu::ShaderSource::Wgsl(
            format!(
                "{}\n{}\n{source}",
                crate::render::shared::view::COMMON,
                include_str!("viewshed/screen.wgsl")
            )
            .into(),
        ),
    })
}

/// The cube's textures: six layers of depths in colors (one more unused: `array_layers`), and the depth buffer each
/// face is drawn with in turn
fn cube(device: &wgpu::Device) -> Cube {
    let texture = |label, format, layers, usage| {
        device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width: CUBE,
                height: CUBE,
                depth_or_array_layers: layers,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage,
            view_formats: &[],
        })
    };
    let colors = texture(
        "viewshed cube",
        crate::render::SCENE_DEPTH_FORMAT,
        crate::render::array_layers(6),
        wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
    );
    let layers = (0..6)
        .map(|layer| {
            colors.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2),
                base_array_layer: layer,
                array_layer_count: Some(1),
                ..Default::default()
            })
        })
        .collect();
    let read = colors.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(wgpu::TextureViewDimension::D2Array),
        ..Default::default()
    });
    let depth = texture(
        "viewshed cube depth",
        crate::gpu::DEPTH,
        1,
        wgpu::TextureUsages::RENDER_ATTACHMENT,
    )
    .create_view(&wgpu::TextureViewDescriptor::default());

    Cube { layers, read, depth }
}

/// The layouts of the comparison's group, the tint's and the outline's
fn layouts(device: &wgpu::Device) -> (wgpu::BindGroupLayout, wgpu::BindGroupLayout, wgpu::BindGroupLayout) {
    let float = wgpu::TextureSampleType::Float { filterable: false };
    let d2 = wgpu::TextureViewDimension::D2;
    let compare_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("viewshed compare"),
        entries: &[
            uniform_entry(0, wgpu::ShaderStages::FRAGMENT, true),
            texture_entry(1, float, d2),
            texture_entry(2, float, wgpu::TextureViewDimension::D2Array),
        ],
    });
    let tint_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("viewshed tint"),
        entries: &[
            uniform_entry(0, wgpu::ShaderStages::FRAGMENT, false),
            texture_entry(1, float, d2),
        ],
    });
    let outline_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("viewshed outline"),
        entries: &[uniform_entry(0, wgpu::ShaderStages::VERTEX_FRAGMENT, false)],
    });

    (compare_layout, tint_layout, outline_layout)
}

/// The outline's pipelines: [faint behind the scene, solid where nothing hides it], over the frame's depth
pub(in crate::engine) fn outline_pipelines(
    engine: &Engine,
    layout: &wgpu::BindGroupLayout,
    module: &wgpu::ShaderModule,
) -> [wgpu::RenderPipeline; 2] {
    let device = &engine.gpu.device;
    let frame_samples = crate::render::multisample(engine.gpu.samples);
    let outline_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("viewshed outline"),
        bind_group_layouts: &[Some(layout)],
        immediate_size: 0,
    });
    let outline = |faint: bool| {
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("viewshed outline"),
            layout: Some(&outline_pipeline_layout),
            vertex: wgpu::VertexState {
                module,
                entry_point: Some("vertex_outline"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: 32,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2],
                })],
            },
            fragment: Some(wgpu::FragmentState {
                module,
                entry_point: Some("fragment_outline"),
                compilation_options: wgpu::PipelineCompilationOptions {
                    constants: &[("FAINT", if faint { 1.0 } else { 0.0 })],
                    ..Default::default()
                },
                targets: &[Some(wgpu::ColorTargetState {
                    format: engine.gpu.config.format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            // Behind the scene, faint; then where nothing hides it, solid
            depth_stencil: Some(wgpu::DepthStencilState {
                format: crate::gpu::DEPTH,
                depth_write_enabled: Some(false),
                depth_compare: Some(if faint {
                    wgpu::CompareFunction::Greater
                } else {
                    wgpu::CompareFunction::LessEqual
                }),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: frame_samples,
            multiview_mask: None,
            cache: None,
        })
    };

    [outline(true), outline(false)]
}

impl Viewshed {
    fn new(engine: &Engine, settings: Settings) -> Self {
        let device = &engine.gpu.device;
        let (compare_layout, tint_layout, outline_layout) = layouts(device);
        let compare_module = module(device, "viewshed compare", include_str!("viewshed/compare.wgsl"));
        let tint_module = module(device, "viewshed tint", include_str!("viewshed/tint.wgsl"));
        let outline_module = module(device, "viewshed outline", include_str!("viewshed/outline.wgsl"));
        // By maximum with the other observers'
        let max = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Max,
        };
        let compare = screen_pipeline(
            device,
            (&compare_module, "fragment_compare"),
            &compare_layout,
            wgpu::ColorTargetState {
                format: ACCUMULATION,
                blend: Some(wgpu::BlendState { color: max, alpha: max }),
                write_mask: wgpu::ColorWrites::ALL,
            },
            (None, wgpu::MultisampleState::default()),
        );
        let frame_target = wgpu::ColorTargetState {
            format: engine.gpu.config.format,
            blend: Some(crate::render::MULTIPLY),
            write_mask: wgpu::ColorWrites::ALL,
        };
        let frame_samples = crate::render::multisample(engine.gpu.samples);
        let tint = screen_pipeline(
            device,
            (&tint_module, "fragment_tint"),
            &tint_layout,
            frame_target,
            (Some(crate::render::no_depth()), frame_samples),
        );
        let volume = screen_pipeline(
            device,
            (&tint_module, "fragment_volume"),
            &tint_layout,
            wgpu::ColorTargetState {
                format: engine.gpu.config.format,
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            },
            (Some(crate::render::no_depth()), frame_samples),
        );
        let buffer = |label, size| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let uniforms = (
            buffer("viewshed compare", SLOT * OBSERVERS as u64),
            buffer("viewshed tint", size_of::<TintUniforms>() as u64),
            buffer("viewshed outline", size_of::<OutlineUniforms>() as u64),
        );
        let outline_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("viewshed outline"),
            layout: &outline_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniforms.2.as_entire_binding(),
            }],
        });

        Self {
            settings,
            compare: (compare, compare_layout),
            tint: (tint, tint_layout),
            volume,
            outline: (
                outline_pipelines(engine, &outline_layout, &outline_module),
                outline_group,
            ),
            cube: cube(device),
            uniforms,
            views: Vec::new(),
            faces: Vec::new(),
            accumulation: None,
            group: None,
            bands: None,
        }
    }

    /// The accumulation at the canvas's `size` and the tint's group reading it, the comparison's group reading the
    /// camera's `depth`: made again when they change
    fn targets(&mut self, device: &wgpu::Device, size: (u32, u32), depth: &wgpu::TextureView) {
        if self.accumulation.as_ref().is_none_or(|(s, ..)| *s != size) {
            let view = device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some("viewshed accumulation"),
                    size: wgpu::Extent3d {
                        width: size.0,
                        height: size.1,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: ACCUMULATION,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                })
                .create_view(&wgpu::TextureViewDescriptor::default());
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("viewshed tint"),
                layout: &self.tint.1,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: self.uniforms.1.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&view),
                    },
                ],
            });

            self.accumulation = Some((size, view, group));
        }
        if self.group.as_ref().is_none_or(|(bound, _)| bound != depth) {
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("viewshed compare"),
                layout: &self.compare.1,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: &self.uniforms.0,
                            offset: 0,
                            size: wgpu::BufferSize::new(size_of::<CompareUniforms>() as u64),
                        }),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(depth),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(&self.cube.read),
                    },
                ],
            });

            self.group = Some((depth.clone(), group));
        }
    }

    /// The frame's uniforms: each observer's (`eyes`, seen from `view`) and its faces' views, the tint's, the outline's
    /// and its bands
    fn write(&mut self, (device, queue): (&wgpu::Device, &wgpu::Queue), view: &View, eyes: &[Eye], frame: Frame) {
        while self.views.len() < 6 * eyes.len() {
            self.views.push(frame.views.separate_group(device));
        }
        self.faces.clear();

        let coverage = coverage_plane(view, self.settings.altitude.map(|a| a * frame.exaggeration));

        for (index, (observer, eye)) in self.settings.observers.iter().zip(eyes).enumerate() {
            let faces: [View; 6] = std::array::from_fn(|face| face_view(view, eye.eye, face as u32, eye.near, eye.far));
            let (axes, cone) = observer.cone.map_or(([DVec3::ZERO; 3], [0.0; 4]), |cone| {
                let (x, y) = cone.tangents();

                (cone.axes(), [x as f32, y as f32, 1.0, 0.0])
            });
            let cone = [cone[0], cone[1], cone[2], if self.settings.volume { 1.0 } else { 0.0 }];
            let at = eye.eye;

            for (face, (buffer, _)) in faces.iter().zip(&self.views[6 * index..6 * index + 6]) {
                crate::render::shared::view::write_as(
                    queue,
                    buffer,
                    face,
                    (0, true),
                    &crate::render::shared::view::NO_CLIP,
                );
            }
            queue.write_buffer(
                &self.uniforms.0,
                index as u64 * SLOT,
                bytemuck::bytes_of(&CompareUniforms {
                    inverse: crate::render::matrix(&view.inverse),
                    faces: faces.each_ref().map(|f| crate::render::clip_matrix(&f.view_proj)),
                    observer: [
                        at.x as f32,
                        at.y as f32,
                        at.z as f32,
                        if frame.flat { 1.0 } else { 0.0 },
                    ],
                    range: [eye.range as f32, eye.near as f32, eye.far as f32, eye.per_metre as f32],
                    axes: axes.map(|a| [a.x as f32, a.y as f32, a.z as f32, 0.0]),
                    cone,
                    size: [frame.size.0 as f32, frame.size.1 as f32, CUBE as f32, coverage.0],
                    plane: coverage.1,
                }),
            );
            self.faces.push(faces);
        }

        let settings = &self.settings;
        let [vr, vg, vb] = settings.visible;
        let [hr, hg, hb] = settings.hidden;

        queue.write_buffer(
            &self.uniforms.1,
            0,
            bytemuck::bytes_of(&TintUniforms {
                visible: [vr, vg, vb, 0.0],
                hidden: [hr, hg, hb, settings.opacity],
            }),
        );
        self.bands = settings.outline.and_then(|[r, g, b]| {
            let mut segments = Vec::new();

            for (observer, eye) in settings.observers.iter().zip(eyes) {
                if let Some(cone) = &observer.cone {
                    cone.outline(eye.eye, eye.range, &mut segments);
                }
            }
            if segments.is_empty() {
                return None;
            }
            queue.write_buffer(
                &self.uniforms.2,
                0,
                bytemuck::bytes_of(&OutlineUniforms {
                    matrix: crate::render::clip_matrix(&view.view_proj),
                    color: [r, g, b, 1.0],
                    size: [frame.size.0 as f32, frame.size.1 as f32, 2.5 * frame.pixel_ratio, 0.0],
                }),
            );

            Some(bands(device, &segments))
        });
    }

    /// Tints the frame drawn so far from the accumulation, then draws the cones' outline over its depth
    pub(in crate::engine) fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        let Some((_, _, group)) = &self.accumulation else {
            return;
        };

        if self.faces.is_empty() {
            return;
        }
        pass.set_pipeline(&self.tint.0);
        pass.set_bind_group(0, group, &[]);
        pass.draw(0..3, 0..1);
        if self.settings.volume {
            pass.set_pipeline(&self.volume);
            pass.draw(0..3, 0..1);
        }
        if let Some((buffer, count)) = &self.bands {
            for pipeline in &self.outline.0 {
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, &self.outline.1, &[]);
                pass.set_vertex_buffer(0, buffer.slice(..));
                pass.draw(0..*count, 0..1);
            }
        }
    }
}

/// The coverage's surface in the local frame of `view` (`altitude`: metres, as the relief's altitudes) as the comparison
/// takes it: its kind (0 none, 1 the plane, 2 the shell round the globe) and the plane's height (z) or the shell's
/// center and radius
fn coverage_plane(view: &View, altitude: Option<f64>) -> (f32, [f32; 4]) {
    let Some(altitude) = altitude else {
        return (0.0, [0.0; 4]);
    };
    let center = isard_core::view::camera::lon_lat(view.center);
    let at = view.geodetic(DVec3::new(center.x, center.y, altitude));

    if view.globe.factor > 0.0 {
        let sphere = view.sphere_center();

        (
            2.0,
            [
                sphere.x as f32,
                sphere.y as f32,
                sphere.z as f32,
                (at - sphere).length() as f32,
            ],
        )
    } else {
        (1.0, [0.0, 0.0, 0.0, at.z as f32])
    }
}

/// What a frame gives the viewshed: the canvas's size (device pixels), its pixel ratio, whether the ground is the
/// plane z = 0 where nothing was drawn, the view binding the faces' groups are made from
#[derive(Clone, Copy)]
struct Frame<'a> {
    size: (u32, u32),
    pixel_ratio: f32,
    flat: bool,
    /// The relief's exaggeration (1 without relief): a coverage's altitude raised as the relief is
    exaggeration: f64,
    views: &'a crate::render::shared::view::ViewBinding,
}

/// The vertices of the outline's bands: per segment two triangles, each vertex its segment's ends and its corner
pub(in crate::engine) fn bands(device: &wgpu::Device, segments: &[[DVec3; 2]]) -> (wgpu::Buffer, u32) {
    use wgpu::util::DeviceExt as _;

    let vertices: Vec<f32> = segments
        .iter()
        .flat_map(|[from, to]| {
            [
                (0.0, -1.0),
                (1.0, -1.0),
                (1.0, 1.0),
                (0.0, -1.0),
                (1.0, 1.0),
                (0.0, 1.0),
            ]
            .into_iter()
            .flat_map(move |(along, across)| {
                [from.x, from.y, from.z, to.x, to.y, to.z]
                    .map(|v| v as f32)
                    .into_iter()
                    .chain([along, across])
            })
        })
        .collect();
    let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("viewshed outline"),
        contents: bytemuck::cast_slice(&vertices),
        usage: wgpu::BufferUsages::VERTEX,
    });

    (buffer, (segments.len() * 6) as u32)
}

impl Engine {
    /// Whether a viewshed is set with observers: the camera's depth of the solid scene is then drawn
    pub(in crate::engine) fn wants_viewshed(&self) -> bool {
        self.viewshed.as_ref().is_some_and(|v| !v.settings.observers.is_empty())
    }

    /// The relief round the viewshed's observers, the projectors throwing an image and along the lines of sight drawn
    /// (`relief_tiles`): its mesh's tiles and the elevation tiles they take their heights from, empty without them or
    /// relief
    pub(in crate::engine) fn observed_relief(&self, view: &View) -> (Vec<TileId>, Vec<TileId>) {
        let Some((terrain, _)) = &self.terrain else {
            return (Vec::new(), Vec::new());
        };
        let viewshed = self.viewshed.iter().flat_map(|v| &v.settings.observers);
        let projectors = self.projectors.iter().flat_map(Projectors::observers);
        let sights = self.sights.iter().flat_map(Sights::reaches);

        // Without observers nor lines, none
        relief_tiles(
            viewshed.chain(projectors).map(Reach::from).chain(sights),
            view.body.circumference(),
            terrain.options.max_z,
        )
    }

    /// The viewshed's frame: its observers' eyes seen from `view`, its targets and uniforms (`depth`: the camera's
    /// depth of the solid scene)
    pub(in crate::engine) fn prepare_viewshed(&mut self, view: &View, size: (u32, u32), depth: &wgpu::TextureView) {
        let Some(mut viewshed) = self.viewshed.take() else {
            return;
        };
        let eyes: Vec<Eye> = viewshed
            .settings
            .observers
            .iter()
            .map(|o| {
                let ground = self.relief_drawn(o.position.x, o.position.y);

                o.eye(view, ground)
            })
            .collect();
        let frame = Frame {
            size,
            pixel_ratio: self.pixel_ratio as f32,
            flat: self.terrain.is_none() && view.globe.factor <= 0.0,
            exaggeration: self.terrain.as_ref().map_or(1.0, |(_, e)| f64::from(*e)),
            views: &self.view_binding,
        };

        viewshed.targets(&self.gpu.device, size, depth);
        viewshed.write((&self.gpu.device, &self.gpu.queue), view, &eyes, frame);
        self.viewshed = Some(viewshed);
    }

    /// Records each observer's cube, then its comparison into the accumulation, before the frame's pass
    pub(in crate::engine) fn encode_viewshed(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        encode: &Encode,
        mut parts: Option<&mut FrameParts>,
    ) {
        let Some(viewshed) = self.viewshed.as_ref().filter(|v| !v.faces.is_empty()) else {
            return;
        };
        let (Some((_, accumulation, _)), Some((_, group))) = (&viewshed.accumulation, &viewshed.group) else {
            return;
        };

        for (observer, faces) in viewshed.faces.iter().enumerate() {
            for (face, view) in faces.iter().enumerate() {
                let writes = parts.as_mut().and_then(|p| p.next(Part::Viewshed));
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("viewshed cube"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &viewshed.cube.layers[face],
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &viewshed.cube.depth,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(1.0),
                            store: wgpu::StoreOp::Discard,
                        }),
                        stencil_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(0),
                            store: wgpu::StoreOp::Discard,
                        }),
                    }),
                    timestamp_writes: writes,
                    ..Default::default()
                });
                let encode = Encode {
                    view,
                    view_group: &viewshed.views[6 * observer + face].1,
                    // The scene as it stands (`NO_CLIP`)
                    clipped: false,
                    ..*encode
                };

                self.encode_solid_depth(&mut pass, &encode, crate::engine::frame::Solid::Observed);
            }

            let writes = parts.as_mut().and_then(|p| p.next(Part::Viewshed));
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("viewshed compare"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: accumulation,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: if observer == 0 {
                            wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)
                        } else {
                            wgpu::LoadOp::Load
                        },
                        store: wgpu::StoreOp::Store,
                    },
                })],
                timestamp_writes: writes,
                ..Default::default()
            });

            pass.set_pipeline(&viewshed.compare.0);
            pass.set_bind_group(0, group, &[(observer as u64 * SLOT) as u32]);
            pass.draw(0..3, 0..1);
        }
    }

    /// Draws the viewshed's tint and outline over the frame, last
    pub(in crate::engine) fn draw_viewshed(&self, pass: &mut wgpu::RenderPass<'_>) {
        if let Some(viewshed) = &self.viewshed {
            viewshed.draw(pass);
        }
    }
}

#[wasm_bindgen]
impl Engine {
    // Shows what can be seen from points, each within its range: `observers` holds 8 numbers per observer (16 at
    // most): longitude, latitude (degrees), metres above the ground, range (metres), then to look one way only heading,
    // tilt, angles of view across and up (degrees), the heading NaN to look all around. What some observer sees is
    // tinted with `visible`, what is hidden from all those that reach it with `hidden` (RGB 0-1), at `opacity`;
    // `outline` (RGB 0-1, or empty) the color of the cones' edges drawn in 3D; `coverage` two numbers: an altitude
    // (metres, as the relief's altitudes; NaN for none), the coverage at that altitude in place of the surfaces' tint,
    // then 1 to draw the space the observers reach as a haze, seen and hidden, up to the scene. (A `//` comment: the
    // `///` ones are
    // copied into the JavaScript bindings)
    /// What can be seen from points, or their coverage at an altitude
    #[wasm_bindgen(js_name = setViewshed)]
    pub fn set_viewshed(
        &mut self,
        observers: &[f64],
        visible: &[f32],
        hidden: &[f32],
        opacity: f32,
        outline: &[f32],
        coverage: &[f64],
    ) {
        let mut settings = Settings::new(observers, visible, hidden, opacity, outline);

        settings.altitude = coverage.first().copied().filter(|a| a.is_finite());
        settings.volume = coverage.get(1).is_some_and(|v| *v > 0.5);

        match &mut self.viewshed {
            Some(viewshed) => viewshed.settings = settings,
            None => self.viewshed = Some(Viewshed::new(self, settings)),
        }
        (self.redraw)();
    }

    /// Removes the viewshed
    #[wasm_bindgen(js_name = clearViewshed)]
    pub fn clear_viewshed(&mut self) {
        if self.viewshed.take().is_some() {
            (self.redraw)();
        }
    }
}
