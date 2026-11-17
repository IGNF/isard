//! The drawing half of a 3D Tiles layer: its pipelines, the frame's draws (a slot of uniforms a tile, its matrix
//! worked out in f64; the finest tiles, then their stand-in parents sorted by the stencil) and their encoding, the
//! meshes then their points, then their Gaussian splats (blended back to front, over the depth of the rest)

use super::Tiles3dLayer;
use super::gpu::{GpuMesh, GpuSplats};
use super::splats;
use crate::layer::{Encode, Frame, FramePass, PassTimes};
use crate::render::layers::points::POINT;
use crate::render::shared::draped::{self, DrapeStyle};
use crate::render::shared::loading::State;
use crate::render::shared::mips::Mips;
use crate::render::shared::overlay::Drape;
use crate::render::{Clippable, PICK_ID_MAX, Shared, shared::table, shared::view};
use glam::DVec3;
use pointcloud::points::STRIDE;
use std::rc::Rc;

/// Bytes between the slots of the tiles' uniforms (WebGPU's offset alignment)
const SLOT: usize = 256;
/// The stencil of the finest tiles drawn; a stand-in parent's is its depth + 1, at most `BACKFILL_MAX`
const FINEST: u32 = 255;
const BACKFILL_MAX: u32 = 254;

/// A tile's uniforms (`tiles3d.wgsl`'s `Tile`)
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct TileUniforms {
    matrix: [f32; 16],
    local: [f32; 16],
    frame: [[f32; 4]; 4],
    own: [f32; 4],
    /// The box and range its vertices are quantized in (`tiles3d::vertices::Quantization`): min x, y, z; the steps;
    /// min u, v and their range
    quantized: [[f32; 4]; 3],
}

const _: () = assert!(size_of::<TileUniforms>() <= SLOT, "a tile's uniforms fit in its slot");

/// The uniforms of a tile's quantization (`TileUniforms::quantized`); a tile without one is never drawn by these
/// pipelines (a 3D Tiles layer's tiles are all quantized), the steps of 1 metre then
fn quantized(q: Option<&tiles3d::vertices::Quantization>) -> [[f32; 4]; 3] {
    q.map_or([[0.0; 4], [1.0, 1.0, 1.0, 0.0], [0.0, 0.0, 1.0, 1.0]], |q| {
        let [x, y, z] = q.min;
        let [sx, sy, sz] = q.step;
        let [u, v] = q.uv_min;
        let [ru, rv] = q.uv_range;

        [[x, y, z, 0.0], [sx, sy, sz, 0.0], [u, v, ru, rv]]
    })
}

/// The layer's uniforms (`tiles3d.wgsl`'s `Layer`)
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct LayerUniforms {
    color: [f32; 4],
    style: [f32; 4],
    drape: [f32; 4],
    night: [f32; 4],
}

/// What a tile's group (2) binds: the version of its features' colors (0: none) and its drape table's generation (0:
/// none). Made again when either changes
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct TileKey(u32, u64);

/// The pipelines of the engine's 3D Tiles layers, made with the first, and what they bind where a tile has nothing
pub struct Pipelines {
    /// Group 1: the tiles' uniforms (a dynamic offset), the layer's, the drape's pool, the sampler
    layer_layout: wgpu::BindGroupLayout,
    /// Group 2: a tile's features' colors and drape table
    tile_layout: wgpu::BindGroupLayout,
    /// Group 3: a primitive's texture
    pub image_layout: wgpu::BindGroupLayout,
    /// Group 3 of the splats: their data
    pub splat_layout: wgpu::BindGroupLayout,
    /// Group 2 of the splats' projection (WebGPU): a tile's order, its splats projected
    pub projection_layout: Option<wgpu::BindGroupLayout>,
    /// The splats' sort on the GPU (WebGPU)
    pub sort: Option<splats::GpuSort>,
    /// The splats drawn off the frame's pass, then laid over it (WebGPU)
    alone: Option<splats::AlonePipelines>,
    /// The frame's format, the splats' own target's
    format: wgpu::TextureFormat,
    draws: Clippable<DrawPipelines>,
    pub mips: Mips,
    pub sampler: wgpu::Sampler,
    /// The group of an untextured primitive (a white texel), the colors of a tile without its own (one transparent
    /// texel), the drape's pool and table without a drape (empty)
    pub white: wgpu::BindGroup,
    no_colors: wgpu::TextureView,
    no_pool: wgpu::TextureView,
    no_page: wgpu::TextureView,
}

impl Pipelines {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue, shared: &Shared) -> Self {
        let [layer_layout, tile_layout, image_layout, splat_layout] = group_layouts(device);
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("3d tiles"),
            source: wgpu::ShaderSource::Wgsl(
                format!(
                    "{}\n{}\n{}\n{}\n{}\n{}",
                    view::COMMON,
                    view::WGSL,
                    table::WGSL,
                    include_str!("tiles3d.wgsl"),
                    draped::wgsl("drape_page", "drape_pool", "linear"),
                    if splats::PROJECTED {
                        concat!(include_str!("splats.wgsl"), "\n", include_str!("sort.wgsl"))
                    } else {
                        ""
                    }
                )
                .into(),
            ),
        });
        let layout = shared.pipeline_layout(device, "3d tiles", &[&layer_layout, &tile_layout, &image_layout]);
        let splat_pipeline_layout =
            shared.pipeline_layout(device, "3d tiles splats", &[&layer_layout, &tile_layout, &splat_layout]);
        let projection_layout = splats::PROJECTED.then(|| splats::projection_layout(device));
        let projection_pipeline_layout = projection_layout.as_ref().map(|projection| {
            shared.pipeline_layout(
                device,
                "3d tiles splats projection",
                &[&layer_layout, projection, &splat_layout],
            )
        });
        let sort =
            splats::PROJECTED.then(|| splats::GpuSort::new(device, &module, shared, (&layer_layout, &splat_layout)));
        let frame_target = shared.color_target(false);
        let alone = splats::PROJECTED.then(|| {
            splats::AlonePipelines::new(
                device,
                &module,
                shared,
                (&layer_layout, &splat_layout),
                (&frame_target, shared.multisample(false)),
            )
        });
        let for_draws = device.clone();
        let targets = [false, true].map(|pick| (shared.color_target(pick), shared.multisample(pick)));
        let format = shared.format;
        let draws = Clippable::new(move |clipped| {
            DrawPipelines::new(
                &for_draws,
                (
                    &module,
                    &layout,
                    &splat_pipeline_layout,
                    projection_pipeline_layout.as_ref(),
                ),
                (&targets, format),
                clipped,
            )
        });
        let texel = |label, rgba| texel(device, queue, label, rgba);
        let white_view = texel("white", [255; 4]);

        Self {
            white: device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("white"),
                layout: &image_layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&white_view),
                }],
            }),
            no_colors: texel("no colors", [0; 4]),
            no_pool: shared.empty_pool.clone(),
            no_page: shared.empty_page.clone(),
            layer_layout,
            tile_layout,
            image_layout,
            splat_layout,
            projection_layout,
            sort,
            alone,
            format: shared.format,
            draws,
            mips: Mips::new(device),
            sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("3d tiles"),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::MipmapFilterMode::Linear,
                ..Default::default()
            }),
        }
    }

    /// The pipelines of the engine's 3D Tiles layers, made with the first
    pub fn of(device: &wgpu::Device, queue: &wgpu::Queue, shared: &Shared) -> Rc<Self> {
        shared
            .tiles3d
            .get_or_init(|| Rc::new(Self::new(device, queue, shared)))
            .clone()
    }
}

/// The pipelines of the 3D Tiles' draws
struct DrawPipelines {
    /// The meshes by [with features][textured]
    meshes: [[wgpu::RenderPipeline; 2]; 2],
    points: wgpu::RenderPipeline,
    /// The splats: blended (premultiplied), tested against the depth without writing it
    splats: wgpu::RenderPipeline,
    /// Their projection, a compute pass before the frame's (WebGPU)
    project: Option<wgpu::ComputePipeline>,
    /// The picking pass's meshes, by [with features]
    pick: [wgpu::RenderPipeline; 2],
    /// Their depth alone, into a scene's depth (the sun's map, the camera's), by [with features]
    depth: [wgpu::RenderPipeline; 2],
    /// The lit windows at night, added on the faces drawn, by [with features]
    lights: [wgpu::RenderPipeline; 2],
}

impl DrawPipelines {
    /// The draws' pipelines, `clipped` cut by the clipping volume; `targets` the frame's and the picking pass's (color,
    /// multisampling), `format` the frame's
    #[expect(
        clippy::too_many_lines,
        reason = "the pipelines of the frame, the picking pass and the depth, one after the other"
    )]
    fn new(
        device: &wgpu::Device,
        (module, layout, splat_layout, projection_layout): (
            &wgpu::ShaderModule,
            &wgpu::PipelineLayout,
            &wgpu::PipelineLayout,
            Option<&wgpu::PipelineLayout>,
        ),
        (targets, format): (
            &[(wgpu::ColorTargetState, wgpu::MultisampleState); 2],
            wgpu::TextureFormat,
        ),
        clipped: bool,
    ) -> Self {
        let vertices = |array_stride, attributes| wgpu::VertexBufferLayout {
            array_stride,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes,
        };
        let (mesh, features) = (
            vertices(tiles3d::vertices::QUANTIZED_STRIDE as u64, &QUANTIZED[..]),
            vertices(4, &FEATURE[..]),
        );
        let point = wgpu::VertexBufferLayout {
            array_stride: STRIDE as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &POINT,
        };
        // `fragment_pick`: into the picking pass, else the frame
        let pipeline = |vertex: &str, buffers: &[Option<wgpu::VertexBufferLayout>], fragment, textured: bool, strip| {
            let pick = fragment == "fragment_pick";
            let constants = [
                ("TEXTURED", if textured { 1.0 } else { 0.0 }),
                crate::render::clip_constant(clipped),
            ];
            let (target, multisample) = &targets[usize::from(pick)];

            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("3d tiles"),
                layout: Some(layout),
                vertex: wgpu::VertexState {
                    module,
                    entry_point: Some(vertex),
                    // The points cut in their vertex shader
                    compilation_options: wgpu::PipelineCompilationOptions {
                        constants: &constants,
                        ..Default::default()
                    },
                    buffers,
                },
                fragment: Some(wgpu::FragmentState {
                    module,
                    entry_point: Some(fragment),
                    compilation_options: wgpu::PipelineCompilationOptions {
                        constants: &constants,
                        ..Default::default()
                    },
                    targets: &[Some(target.clone())],
                }),
                primitive: wgpu::PrimitiveState {
                    topology: if strip {
                        wgpu::PrimitiveTopology::TriangleStrip
                    } else {
                        wgpu::PrimitiveTopology::TriangleList
                    },
                    ..Default::default()
                },
                depth_stencil: Some(depth_stencil()),
                multisample: *multisample,
                multiview_mask: None,
                cache: None,
            })
        };
        let with = [Some(mesh.clone()), Some(features)];
        let plain = [Some(mesh)];
        let meshes = [false, true].map(|featured| {
            [false, true].map(|textured| {
                if featured {
                    pipeline("vertex", &with, "fragment", textured, false)
                } else {
                    pipeline("vertex_plain", &plain, "fragment", textured, false)
                }
            })
        });
        let points = pipeline("vertex_point", &[Some(point)], "fragment_point", false, true);
        let depth = [("vertex_plain", &plain[..]), ("vertex", &with[..])].map(|(vertex, buffers)| {
            crate::render::depth_pipeline(
                device,
                layout,
                (module, vertex, "fragment_clip_depth", clipped),
                buffers,
                wgpu::PrimitiveState::default(),
                depth_stencil().stencil,
            )
        });
        let lights = [("vertex_plain", &plain[..]), ("vertex", &with[..])].map(|(vertex, buffers)| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("3d tiles lights"),
                layout: Some(layout),
                vertex: wgpu::VertexState {
                    module,
                    entry_point: Some(vertex),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    buffers,
                },
                fragment: Some(wgpu::FragmentState {
                    module,
                    entry_point: Some("fragment_lights"),
                    compilation_options: wgpu::PipelineCompilationOptions {
                        constants: &[crate::render::clip_constant(clipped)],
                        ..Default::default()
                    },
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(crate::render::ADD),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: Some(crate::render::lights_depth()),
                multisample: targets[0].1,
                multiview_mask: None,
                cache: None,
            })
        });
        let splats = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("3d tiles splats"),
            layout: Some(splat_layout),
            vertex: wgpu::VertexState {
                module,
                entry_point: Some(if splats::PROJECTED {
                    "vertex_projected"
                } else {
                    "vertex_splat"
                }),
                compilation_options: wgpu::PipelineCompilationOptions {
                    constants: &[crate::render::clip_constant(clipped)],
                    ..Default::default()
                },
                buffers: &[Some(if splats::PROJECTED {
                    splats::PROJECTED_VERTICES
                } else {
                    wgpu::VertexBufferLayout {
                        array_stride: 4,
                        step_mode: wgpu::VertexStepMode::Instance,
                        attributes: &wgpu::vertex_attr_array![0 => Uint32],
                    }
                })],
            },
            fragment: Some(wgpu::FragmentState {
                module,
                entry_point: Some("fragment_splat"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                depth_write_enabled: Some(false),
                stencil: wgpu::StencilState {
                    write_mask: 0,
                    ..depth_stencil().stencil
                },
                ..depth_stencil()
            }),
            multisample: targets[0].1,
            multiview_mask: None,
            cache: None,
        });
        let pick = [
            pipeline("vertex_plain", &plain, "fragment_pick", false, false),
            pipeline("vertex", &with, "fragment_pick", false, false),
        ];

        let project = projection_layout.map(|layout| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("3d tiles splats projection"),
                layout: Some(layout),
                module,
                entry_point: Some("project"),
                compilation_options: wgpu::PipelineCompilationOptions {
                    constants: &[crate::render::clip_constant(clipped)],
                    ..Default::default()
                },
                cache: None,
            })
        });

        Self {
            meshes,
            points,
            splats,
            project,
            pick,
            depth,
            lights,
        }
    }
}

/// A model's mesh's attributes (position, uv, in f32), a 3D Tiles mesh's quantized (`tiles3d::vertices::Quantization`:
/// its position in two words, its uv in unorm16), the feature of their vertices
pub(crate) const MESH: [wgpu::VertexAttribute; 2] = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x2];
const QUANTIZED: [wgpu::VertexAttribute; 2] = wgpu::vertex_attr_array![0 => Uint32x2, 1 => Unorm16x2];
pub(crate) const FEATURE: [wgpu::VertexAttribute; 1] = wgpu::vertex_attr_array![2 => Float32];

/// The layouts of the layer's group (1: the tiles' uniforms with a dynamic offset, the layer's, the drape's pool, the
/// sampler), a tile's (2: its features' colors and drape table), a primitive's (3: its texture) and splats' (3: their
/// data, read by the vertex shader)
fn group_layouts(device: &wgpu::Device) -> [wgpu::BindGroupLayout; 4] {
    let texture = |binding, sample_type, view_dimension| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type,
            view_dimension,
            multisampled: false,
        },
        count: None,
    };
    let uniform = |binding, dynamic| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: crate::render::UNIFORM_STAGES,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: dynamic,
            min_binding_size: wgpu::BufferSize::new(if dynamic { size_of::<TileUniforms>() as u64 } else { 0 }),
        },
        count: None,
    };
    let filterable = wgpu::TextureSampleType::Float { filterable: true };
    let layer_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("3d tiles"),
        entries: &[
            uniform(0, true),
            uniform(1, false),
            texture(2, filterable, wgpu::TextureViewDimension::D2Array),
            wgpu::BindGroupLayoutEntry {
                binding: 3,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
        ],
    });
    let tile_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("3d tiles tile"),
        entries: &[
            // The features' colors, read by the vertex shader too (a feature hidden)
            wgpu::BindGroupLayoutEntry {
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ..texture(
                    0,
                    wgpu::TextureSampleType::Float { filterable: false },
                    wgpu::TextureViewDimension::D2,
                )
            },
            texture(1, wgpu::TextureSampleType::Uint, wgpu::TextureViewDimension::D2),
        ],
    });
    let image_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("3d tiles image"),
        entries: &[texture(0, filterable, wgpu::TextureViewDimension::D2)],
    });

    let splat_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("3d tiles splats"),
        entries: &[wgpu::BindGroupLayoutEntry {
            visibility: if splats::PROJECTED {
                wgpu::ShaderStages::COMPUTE
            } else {
                wgpu::ShaderStages::VERTEX
            },
            ..texture(0, wgpu::TextureSampleType::Uint, wgpu::TextureViewDimension::D2)
        }],
    });

    [layer_layout, tile_layout, image_layout, splat_layout]
}

/// A texture of one RGBA8 texel
fn texel(device: &wgpu::Device, queue: &wgpu::Queue, label: &str, rgba: [u8; 4]) -> wgpu::TextureView {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d::default(),
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });

    queue.write_texture(
        texture.as_image_copy(),
        &rgba,
        wgpu::TexelCopyBufferLayout::default(),
        wgpu::Extent3d::default(),
    );
    texture.create_view(&wgpu::TextureViewDescriptor::default())
}

/// Depth tested and written; the stencil holding the finest level drawn at each pixel: a tile passes where its
/// reference is at least what is there (`FINEST` for the selected tiles, a parent's depth + 1 for a stand-in, which
/// passes only over coarser values, its own fragments included: its surface still sorts by depth), and leaves it
fn depth_stencil() -> wgpu::DepthStencilState {
    let face = wgpu::StencilFaceState {
        compare: wgpu::CompareFunction::GreaterEqual,
        fail_op: wgpu::StencilOperation::Keep,
        depth_fail_op: wgpu::StencilOperation::Keep,
        pass_op: wgpu::StencilOperation::Replace,
    };

    wgpu::DepthStencilState {
        format: crate::gpu::DEPTH,
        depth_write_enabled: Some(true),
        depth_compare: Some(wgpu::CompareFunction::LessEqual),
        stencil: wgpu::StencilState {
            front: face,
            back: face,
            read_mask: 0xff,
            write_mask: 0xff,
        },
        bias: wgpu::DepthBiasState::default(),
    }
}

/// A tile's frame (`TileUniforms::frame`): its anchor's up and height over the ellipsoid, a number of the tile's own
/// (`tile`: its index in the tree, the same from frame to frame), its drape (`table`: its table, once built)
fn tile_frame(anchor: DVec3, tile: usize, table: Option<&Drape>) -> [[f32; 4]; 4] {
    let geodetic = isard_core::body::geodesy::from_ecef(anchor);
    let [_, _, up] = isard_core::body::geodesy::enu(geodetic.x, geodetic.y);
    // The drape's first page, its level + 1 (0: none) and its rows
    let (first, level, rows) = match table.and_then(|drape| Some((drape.table()?, drape))) {
        Some(((first, level), drape)) => (
            first,
            f32::from(level) + 1.0,
            isard_core::view::page::drape_rows(|m| drape.cells(m), anchor),
        ),
        None => ((0, 0), 0.0, [0.0; 8]),
    };

    [
        [up.x as f32, up.y as f32, up.z as f32, geodetic.z as f32],
        [(tile % 4096) as f32, level, first.0 as f32, first.1 as f32],
        [rows[0], rows[1], rows[2], rows[3]],
        [rows[4], rows[5], rows[6], rows[7]],
    ]
}

/// A tile's splats, a piece a file (`addSplats`): each by the depth of its box's farthest corner along `direction` (a
/// capture's background, kilometres across, before the scene in front of it), then in the order they draw, the
/// farthest first (a few, by insertion)
fn order_pieces(pieces: &mut [GpuSplats], direction: [f32; 3]) {
    for piece in pieces.iter_mut() {
        let [lo, hi] = piece.bounds;

        piece.depth = (0..3)
            .map(|i| lo[i].mul_add(direction[i], 0.0).max(hi[i] * direction[i]))
            .sum();
    }
    for i in 1..pieces.len() {
        let mut j = i;

        while j > 0 && pieces[j - 1].depth < pieces[j].depth {
            pieces.swap(j - 1, j);
            j -= 1;
        }
    }
}

/// A tile drawn this frame: its index in the tree and its stencil reference
pub struct TileDraw {
    tile: usize,
    reference: u32,
}

/// The layer's draws and their groups, made by `prepare_draws`
#[derive(Default)]
pub struct Draws {
    tiles: Vec<TileDraw>,
    /// The tiles' first handles in the picking pass, and the tiles (`tiles3dFeature`)
    pub picked: Vec<(u32, usize)>,
    /// The tiles' uniforms, a slot each, and the buffer holding them
    bytes: Vec<u8>,
    buffer: Option<wgpu::Buffer>,
    uniforms: Option<wgpu::Buffer>,
    /// The layer's group (1), and the drape's pool it binds
    group: Option<(Option<wgpu::TextureView>, wgpu::BindGroup)>,
    /// The draws (their index in `tiles`) of the tiles with splats, the farthest first
    splatted: Vec<usize>,
    /// What the splats' sorting works in
    sorting: (Vec<u32>, tiles3d::vertices::SplatSorting),
    /// Tiles whose splats wait for a frame to be sorted (past `splats::BUDGET`)
    pub unsorted: bool,
    /// The splats' own target (WebGPU), while the layer draws some
    alone: Option<splats::Alone>,
}

impl Draws {
    /// The splats of the frame's tiles
    pub fn splats_drawn(&self, states: &crate::render::shared::loading::States<GpuMesh>) -> usize {
        self.splatted
            .iter()
            .filter_map(|&k| match states.get(self.tiles.get(k)?.tile) {
                Some(State::Ready(mesh)) => Some(mesh.splats.iter().map(|s| s.count as usize).sum::<usize>()),
                _ => None,
            })
            .sum()
    }
}

impl Tiles3dLayer {
    /// The tiles of the frame to draw (the selected ones, then their stand-ins), their uniforms written, their groups
    /// and the layer's made where what they bind changed; `drape`: the raster draped on the layer
    pub(super) fn prepare_draws(
        &mut self,
        frame: &Frame,
        drape: Option<(&crate::render::layers::raster::RasterSource, DrapeStyle)>,
    ) {
        let view = frame.view;
        let mut draws = std::mem::take(&mut self.draws);
        let level = |i: usize| (i, (self.tree.nodes[i].depth + 1).min(BACKFILL_MAX));
        // The stand-ins, then the tiles fading out, drawn as stand-ins too: only where the tiles replacing them (drawn
        // before) are not drawn yet
        let levels = self.selection.backfill.iter().map(|&i| level(i));
        let order = self
            .selection
            .draw
            .iter()
            .map(|&i| (i, FINEST))
            .chain(levels)
            .chain(self.fades.leaving().map(level));

        draws.tiles.clear();
        draws.bytes.clear();
        draws.picked.clear();

        // The tiles' first handles in the picking pass, 24 bits in all
        let mut base = 0u32;

        for (tile, reference) in order {
            let Some(State::Ready(mesh)) = self.states.get(tile) else {
                continue;
            };
            let table = drape.and_then(|_| self.tables.get(tile)?.as_ref());
            let by_feature = self.feature_colors.is_some() && mesh.colors.is_some() && mesh.colors_version > 0;
            // Its handles in the picking pass: one a feature, one at least (the tile as a whole)
            let handles = mesh.feature_count.max(1);
            let uniforms = TileUniforms {
                matrix: crate::render::clip_matrix(&(view.view_proj * view.ecef_matrix(mesh.anchor))),
                local: crate::render::matrix(&view.ecef_matrix(mesh.anchor)),
                frame: tile_frame(mesh.anchor, tile, table),
                own: [
                    if by_feature { 1.0 } else { 0.0 },
                    base as f32,
                    handles as f32,
                    self.fades.weight(tile),
                ],
                quantized: quantized(mesh.quantization.as_ref()),
            };

            if base.saturating_add(handles) < PICK_ID_MAX {
                draws.picked.push((base, tile));
                base += handles;
            }

            draws.bytes.extend_from_slice(bytemuck::bytes_of(&uniforms));
            draws.bytes.resize(draws.tiles.len() * SLOT + SLOT, 0);
            draws.tiles.push(TileDraw { tile, reference });
        }

        self.tile_groups(frame.device, &draws.tiles, drape.is_some());
        self.sort_splats(frame, &mut draws);
        // Splats drawn off the frame's pass, single-sampled, hidden by the scene's depth (WebGPU)
        draws.alone = match (&self.pipelines.alone, frame.scene_depth) {
            (Some(pipelines), Some(depth)) if !draws.splatted.is_empty() => {
                let size = (
                    (frame.camera.width * frame.pixel_ratio).round() as u32,
                    (frame.camera.height * frame.pixel_ratio).round() as u32,
                );

                Some(splats::Alone::of(
                    frame.device,
                    pipelines,
                    draws.alone.take(),
                    (depth, size),
                    self.pipelines.format,
                ))
            }
            _ => None,
        };
        self.write_draws(frame, &mut draws, drape);
        self.draws = draws;
    }

    /// The tiles with splats, the farthest first; those the view turned from sorted again: on the GPU, in a worker, or
    /// here the nearest first, up to `splats::BUDGET` splats a frame (the others wait for the next)
    fn sort_splats(&mut self, frame: &Frame, draws: &mut Draws) {
        let view = frame.view;
        // Each tile's draw, depth (the clip w of its anchor) and view direction in its frame
        let mut by_depth: Vec<(usize, f64, [f32; 3])> = Vec::new();

        for (k, draw) in draws.tiles.iter().enumerate() {
            let Some(State::Ready(mesh)) = self.states.get(draw.tile) else {
                continue;
            };

            if mesh.splats.is_empty() {
                continue;
            }

            let row = (view.view_proj * view.ecef_matrix(mesh.anchor)).row(3);

            by_depth.push((k, row.w, row.truncate().normalize_or_zero().as_vec3().to_array()));
        }
        by_depth.sort_by(|a, b| b.1.total_cmp(&a.1));

        let mut budget = splats::BUDGET;

        draws.unsorted = false;
        for &(k, _, direction) in by_depth.iter().rev() {
            let Some(State::Ready(mesh)) = draws.tiles.get(k).and_then(|draw| self.states.get_mut(draw.tile)) else {
                continue;
            };

            if let Some(layout) = &self.pipelines.projection_layout {
                mesh.project_splats(frame.device, layout);
            }
            order_pieces(&mut mesh.splats, direction);
            // On WebGPU, sorted on the GPU, as many as there are
            if let Some(sort) = &self.pipelines.sort {
                mesh.sort_splats_on_gpu(direction, (frame.device, frame.queue), sort);
                continue;
            }
            for piece in &mut mesh.splats {
                // The WebGL2 fallback's (WebGPU sorts on the GPU above: none of this in its module)
                if !splats::PROJECTED {
                    splats::receive(piece, frame.queue);
                }
                if !splats::turned(piece, direction) {
                    continue;
                }
                // In a worker when there is a pool: as many as there are, off this thread
                if !splats::PROJECTED
                    && let Some(loader) = &self.loader
                {
                    if piece.worker.is_none() {
                        piece.worker = splats::WorkerSort::new(loader, &self.splat_inbox);
                    }
                    if piece.worker.is_some() {
                        splats::sort_in_worker(piece, direction, &self.redraw);
                        continue;
                    }
                }
                if budget == 0 {
                    draws.unsorted = true;
                    continue;
                }
                splats::resort(piece, direction, frame.queue, &mut draws.sorting);
                budget = budget.saturating_sub(piece.count as usize);
            }
        }

        draws.splatted.clear();
        draws.splatted.extend(by_depth.into_iter().map(|(k, ..)| k));
    }

    /// The group (2) of each tile drawn: made again when its features' colors or its drape table changed
    fn tile_groups(&mut self, device: &wgpu::Device, tiles: &[TileDraw], draped: bool) {
        let pipelines = &self.pipelines;

        for draw in tiles {
            let table = self.tables.get(draw.tile).and_then(Option::as_ref).filter(|_| draped);
            let Some(State::Ready(mesh)) = self.states.get_mut(draw.tile) else {
                continue;
            };
            let colors = mesh.colors.as_ref().filter(|_| mesh.colors_version > 0);
            let page = table.and_then(Drape::texture);
            let key = TileKey(
                colors.map_or(0, |_| mesh.colors_version),
                page.map_or(0, |_| table.map_or(0, Drape::generation)),
            );

            if mesh.group.as_ref().is_some_and(|(k, _)| *k == key) {
                continue;
            }

            let colors = colors.map(|t| t.create_view(&wgpu::TextureViewDescriptor::default()));
            let page = page.map(|t| t.create_view(&wgpu::TextureViewDescriptor::default()));
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("3d tiles tile"),
                layout: &pipelines.tile_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(colors.as_ref().unwrap_or(&pipelines.no_colors)),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(page.as_ref().unwrap_or(&pipelines.no_page)),
                    },
                ],
            });

            mesh.group = Some((key, group));
        }
    }

    /// Writes the tiles' uniforms (their buffer grown as needed) and the layer's; its group made again when the buffer
    /// or the drape's pool changed
    fn write_draws(
        &self,
        frame: &Frame,
        draws: &mut Draws,
        drape: Option<(&crate::render::layers::raster::RasterSource, DrapeStyle)>,
    ) {
        let device = frame.device;
        let size = draws.bytes.len().max(SLOT) as u64;

        if draws.buffer.as_ref().is_none_or(|b| b.size() < size) {
            draws.buffer = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("3d tiles"),
                size: size.next_power_of_two(),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
            draws.group = None;
        }

        let uniforms = draws.uniforms.get_or_insert_with(|| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("3d tiles layer"),
                size: size_of::<LayerUniforms>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        });
        let [r, g, b] = self.color.unwrap_or([1.0; 3]);
        let [drape_opacity, saturation] =
            drape.map_or([0.0, 1.0], |(source, style)| style.strength(source, self.opacity));
        let ratio = frame.pixel_ratio;

        frame.queue.write_buffer(
            uniforms,
            0,
            bytemuck::bytes_of(&LayerUniforms {
                color: [r, g, b, if self.color.is_some() { 1.0 } else { 0.0 }],
                style: [
                    self.opacity,
                    if self.facades { 1.0 } else { 0.0 },
                    if drape.is_some_and(|(_, style)| style.all_faces) {
                        1.0
                    } else {
                        0.0
                    },
                    (self.point_size * ratio) as f32,
                ],
                drape: [
                    drape_opacity,
                    saturation,
                    (frame.camera.width * ratio / 2.0) as f32,
                    (frame.camera.height * ratio / 2.0) as f32,
                ],
                night: [frame.night, 0.0, 0.0, 0.0],
            }),
        );

        let Some(buffer) = &draws.buffer else {
            return;
        };

        if !draws.bytes.is_empty() {
            frame.queue.write_buffer(buffer, 0, &draws.bytes);
        }

        let pool = drape.map(|(source, _)| source.pool().clone());

        if draws.group.as_ref().is_none_or(|(bound, _)| *bound != pool) {
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("3d tiles"),
                layout: &self.pipelines.layer_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer,
                            offset: 0,
                            size: wgpu::BufferSize::new(size_of::<TileUniforms>() as u64),
                        }),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: uniforms.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(pool.as_ref().unwrap_or(&self.pipelines.no_pool)),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::Sampler(&self.pipelines.sampler),
                    },
                ],
            });

            draws.group = Some((pool, group));
        }
    }

    /// Records the frame's meshes, then their points: the stencil cleared first, each tile with its reference
    pub(super) fn encode_draws(&self, frame: &mut FramePass<'_>, encode: &Encode) {
        let draws = &self.draws;
        let Some((_, group)) = &draws.group else {
            return;
        };

        if draws.tiles.is_empty() {
            return;
        }
        frame.own_stencil();

        let pass = frame.render();
        let meshes = || {
            draws
                .tiles
                .iter()
                .enumerate()
                .filter_map(|(k, draw)| match self.states.get(draw.tile) {
                    Some(State::Ready(mesh)) => Some((k, draw, mesh)),
                    _ => None,
                })
        };
        let bind = |pass: &mut wgpu::RenderPass<'static>, k: usize, draw: &TileDraw, mesh: &GpuMesh| {
            let Some((_, tile_group)) = &mesh.group else {
                return false;
            };

            pass.set_bind_group(1, group, &[(k * SLOT) as u32]);
            pass.set_bind_group(2, tile_group, &[]);
            pass.set_stencil_reference(draw.reference);

            true
        };

        let pipelines = self.pipelines.draws.get(encode.clipped);

        pass.set_bind_group(0, encode.view_group, &[]);
        self.record_meshes(pass, |features, textured| {
            Some(&pipelines.meshes[usize::from(features)][usize::from(textured)])
        });
        if meshes().any(|(_, _, mesh)| !mesh.points.is_empty()) {
            pass.set_pipeline(&pipelines.points);
            pass.set_bind_group(3, &self.pipelines.white, &[]);
            for (k, draw, mesh) in meshes() {
                if mesh.points.is_empty() || !bind(pass, k, draw, mesh) {
                    continue;
                }
                for points in &mesh.points {
                    pass.set_vertex_buffer(0, points.buffer.slice(..));
                    pass.draw(0..4, 0..points.count);
                }
            }
        }
        if draws.splatted.is_empty() {
            return;
        }
        // Drawn off the frame already: laid over it
        if let (Some(alone), Some(laid)) = (&draws.alone, &self.pipelines.alone) {
            alone.compose(pass, laid);

            return;
        }
        pass.set_pipeline(&pipelines.splats);
        for &k in &draws.splatted {
            let Some(draw) = draws.tiles.get(k) else {
                continue;
            };
            let Some(State::Ready(mesh)) = self.states.get(draw.tile) else {
                continue;
            };

            if !bind(pass, k, draw, mesh) {
                continue;
            }
            // A file's pieces in their order, the farthest first (`sort_splats`)
            for piece in &mesh.splats {
                pass.set_bind_group(3, &piece.group, &[]);
                match &piece.projection {
                    Some(projection) => pass.set_vertex_buffer(0, projection.buffer.slice(..)),
                    None if splats::PROJECTED => continue,
                    None => pass.set_vertex_buffer(0, piece.order.slice(..)),
                }
                pass.draw(0..4, 0..piece.count);
            }
        }
    }

    /// Records the projection of the frame's splats (WebGPU), a compute pass before the frame's
    pub(super) fn encode_projection(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        encode: &Encode,
        times: &mut PassTimes<'_, '_>,
    ) {
        let draws = &self.draws;
        let (Some(project), Some((_, group))) = (&self.pipelines.draws.get(encode.clipped).project, &draws.group)
        else {
            return;
        };

        if draws.splatted.is_empty() {
            return;
        }

        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("3d tiles splats projection"),
            timestamp_writes: times.compute(),
        });

        pass.set_pipeline(project);
        pass.set_bind_group(0, encode.view_group, &[]);
        for &k in &draws.splatted {
            let Some(State::Ready(mesh)) = draws.tiles.get(k).and_then(|d| self.states.get(d.tile)) else {
                continue;
            };

            pass.set_bind_group(1, group, &[(k * SLOT) as u32]);
            for piece in &mesh.splats {
                splats::dispatch(&mut pass, piece, (project, self.pipelines.sort.as_ref()));
            }
        }
        drop(pass);

        // Then drawn into their own target, back to front, the farthest tiles first
        let (Some(alone), Some(pipelines)) = (&draws.alone, &self.pipelines.alone) else {
            return;
        };
        let mut pass = alone.begin(encoder, pipelines, times.render());

        pass.set_bind_group(0, encode.view_group, &[]);
        for &k in &draws.splatted {
            let Some(State::Ready(mesh)) = draws.tiles.get(k).and_then(|d| self.states.get(d.tile)) else {
                continue;
            };

            pass.set_bind_group(1, group, &[(k * SLOT) as u32]);
            for piece in &mesh.splats {
                let Some(projection) = &piece.projection else {
                    continue;
                };

                pass.set_bind_group(3, &piece.group, &[]);
                pass.set_vertex_buffer(0, projection.buffer.slice(..));
                pass.draw(0..4, 0..piece.count);
            }
        }
    }

    /// Records the frame's meshes into a picking pass: each feature its handle, the stencil cleared first
    pub(super) fn encode_pick_draws(&self, pass: &mut wgpu::RenderPass<'_>, encode: &Encode) {
        if self.draws.group.is_none() || self.draws.tiles.is_empty() {
            return;
        }
        let pipelines = self.pipelines.draws.get(encode.clipped);

        pass.set_bind_group(0, encode.view_group, &[]);
        self.record_meshes(pass, |features, _| Some(&pipelines.pick[usize::from(features)]));
    }

    /// Records the frame's meshes' depth into a scene's depth (the sun's map, the camera's: their stand-ins sorted by
    /// the stencil the same way)
    pub(super) fn encode_depth_draws(&self, pass: &mut wgpu::RenderPass<'_>, encode: &Encode) {
        if self.draws.group.is_none() || self.draws.tiles.is_empty() {
            return;
        }
        let pipelines = self.pipelines.draws.get(encode.clipped);

        pass.set_bind_group(0, encode.view_group, &[]);
        self.record_meshes(pass, |features, _| Some(&pipelines.depth[usize::from(features)]));
    }

    /// Records the lit windows at night of the untextured meshes' walls, on the very faces drawn
    pub(super) fn encode_lights_draws(&self, pass: &mut wgpu::RenderPass<'_>, encode: &Encode) {
        if self.draws.group.is_none() || self.draws.tiles.is_empty() {
            return;
        }
        let pipelines = self.pipelines.draws.get(encode.clipped);

        pass.set_bind_group(0, encode.view_group, &[]);
        // A textured mesh has its lights in its photos
        self.record_meshes(pass, |features, textured| {
            (!textured).then(|| &pipelines.lights[usize::from(features)])
        });
    }

    /// Records the meshes of the tiles drawn, a tile's groups and stencil reference set, each primitive with the
    /// pipeline `pipeline` gives (with features, textured), none: left out
    fn record_meshes<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'_>,
        pipeline: impl Fn(bool, bool) -> Option<&'a wgpu::RenderPipeline>,
    ) {
        let draws = &self.draws;
        let Some((_, group)) = &draws.group else {
            return;
        };

        for (k, draw) in draws.tiles.iter().enumerate() {
            let Some(State::Ready(mesh)) = self.states.get(draw.tile) else {
                continue;
            };
            let Some((_, tile_group)) = &mesh.group else {
                continue;
            };

            pass.set_bind_group(1, group, &[(k * SLOT) as u32]);
            pass.set_bind_group(2, tile_group, &[]);
            pass.set_stencil_reference(draw.reference);
            for primitive in &mesh.primitives {
                let texture = primitive.texture.and_then(|t| mesh.textures.get(t));
                let Some(pipeline) = pipeline(primitive.features.is_some(), texture.is_some()) else {
                    continue;
                };

                pass.set_pipeline(pipeline);
                pass.set_bind_group(3, texture.map_or(&self.pipelines.white, |(_, g)| g), &[]);
                pass.set_vertex_buffer(0, primitive.vertices.slice(..));
                if let Some(features) = &primitive.features {
                    pass.set_vertex_buffer(1, features.slice(..));
                }
                pass.set_index_buffer(primitive.indices.slice(..), primitive.index_format);
                pass.draw_indexed(0..primitive.count, 0, 0..1);
            }
        }
    }
}
