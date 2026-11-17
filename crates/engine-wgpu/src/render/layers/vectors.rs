//! Vector tiles drawn as geometry: the fills, lines, circles and buildings of a vector style's tiles, tessellated and
//! drawn on the globe and the relief as the fill, line, circle and extrusion layers draw theirs, sharp at any zoom and
//! pitch, restyled without building the tiles again.
//!
//! One layer holds the style layers drawn (its sublayers: `isard_core::mesh::vector_layer::Sublayer`) and the tiles (by key),
//! each with the geometry of every sublayer, one after the other, and one feature table. A frame draws sublayer after
//! sublayer, each over every tile in view, so that the style's order holds across the tiles: a translucent line
//! sublayer takes one stencil reference for all its tiles, a fill sublayer in relief one shadow volume.
//!
//! The pipelines are the engine's (`Pipelines`), shared by the layers; a layer keeps its sublayers' uniforms in two
//! buffers, a slot of `SLOT` bytes a sublayer, bound with dynamic offsets: the feature uniforms (in each tile's group,
//! 2) and the uniforms of what the sublayer draws (in the layer's group, 3, with the icon atlas of the patterns).
//!
//! The page clips the geometry to its tile: the tiles meet at their edges without overlapping. A tile is in `tile`, the
//! JavaScript API in `bindings`.

mod bindings;
#[cfg(not(feature = "webgl"))]
mod sort;
mod tile;

use crate::layer::{Encode, Frame, FramePass, Layer, PassTimes};
use crate::render::layers::extrusions::BlockUniforms;
use crate::render::layers::features::lines::{self, RELIEF_SEGMENTS};
use crate::render::layers::features::{self, FeatureUniforms, fills};
use crate::render::layers::tiles3d::state::Unloadable;
use crate::render::shared::draped::DrapeStyle;
use crate::render::{Clippable, PipelineParts, Shared, shared::overlay, shared::view};
use glam::DVec2;
use isard_core::mesh::pieces::{self, Grid};
use isard_core::mesh::points::Point;
use isard_core::mesh::shapes::{Block, Vertex};
use isard_core::mesh::vector_layer::{Kind, Sublayer, pattern_origin, prism_heights};
use isard_core::mesh::vector_tiles::TilePiece;
use isard_core::style::Layout;
use isard_core::view::anchor;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;
use tile::Tile;

/// Bytes of a sublayer's slot in the layer's uniform buffers (the offset alignment of uniform bindings)
const SLOT: u64 = 256;
/// Highest block above its ground, metres, to bound the tiles in view (the tallest towers are lower)
const MAX_HEIGHT: f64 = 1000.0;
/// How far the light of a lit street spreads past its width at night (CSS pixels)
const STREET_GLOW_PX: f64 = 10.0;
/// The side of the grid of a tile with no extent yet (no fill nor line: its points come after it)
const EMPTY_SIZE: f64 = 1e-9;

/// The features' styles of every tile: a color, a line's width and offset or a block's height and base height, the
/// zoom range it shows over, then the color at the last zoom of the tile's range
const LAYOUT: Layout = Layout::VECTOR;

/// The declarations of the vector tiles' lines (`lines::WGSL` after them): a sublayer's uniforms (as a line layer's,
/// then the joins, the miter limit and the translation along the ground, the icon atlas's size), the line table of a tile, the icon
/// atlas
const LINE_DECLARATIONS: &str = "
struct Line {
  dash: vec4<f32>,
  params: vec4<f32>,
  joins: vec4<f32>,
  atlas: vec4<f32>,
}

@group(3) @binding(0) var<uniform> line: Line;
@group(3) @binding(1) var icon_atlas: texture_2d<f32>;
@group(2) @binding(6) var line_table: texture_2d<f32>;
";

/// A line sublayer's slot, as `LINE_DECLARATIONS` reads it
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct LineSlot {
    dash: [f32; 4],
    params: [f32; 4],
    joins: [f32; 4],
    atlas: [f32; 4],
}

/// What a vector tile layer's group (3) binds: the icon atlas, the relief's ground depth, the pixels' colors of its fill
/// sublayers over the relief
type Bound = (
    Option<wgpu::TextureView>,
    Option<wgpu::TextureView>,
    Option<wgpu::TextureView>,
);

/// The pixels' colors over the relief of fill sublayers of colors of their own: a layer of the array per sublayer
const PIXEL_COLORS: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// The ground point under each pixel (`vectors/ground.wgsl`): its offset from the camera center, as f32 bits
const GROUND_POINTS: wgpu::TextureFormat = wgpu::TextureFormat::Rg32Uint;

/// The uniforms of a tile's pass of its pixels' colors (`vectors/pixels.wgsl`)
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct PixelUniforms {
    center_hi: [f32; 2],
    center_lo: [f32; 2],
    grid_min: [f32; 4],
    grid: [f32; 4],
}

/// The uniforms of the pass of the ground points (`vectors/ground.wgsl`)
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct PointUniforms {
    center_hi: [f32; 2],
    center_lo: [f32; 2],
    inverse: [f32; 16],
    screen: [f32; 4],
}

/// The pixels' colors over the relief (`PIXEL_COLORS`) at the canvas's size: the array, a view of each of its layers
/// (one a fill sublayer of colors of their own); the ground point under each pixel (`GROUND_POINTS`), its pass's
/// uniforms and group (the relief's depth it reads)
struct PixelColors {
    size: (u32, u32),
    array: wgpu::TextureView,
    layers: Vec<wgpu::TextureView>,
    points: wgpu::TextureView,
    /// The ground's depth, and each pixel's tile marked in the stencil (`pixel_states`)
    depth: wgpu::TextureView,
    point_uniforms: wgpu::Buffer,
    point_group: Option<(wgpu::TextureView, wgpu::BindGroup)>,
}

/// Layers of the pixels' colors at least: the WebGL2 fallback makes a texture of one layer a plain 2D texture, which
/// the shader's array then never reads
const MIN_PIXEL_LAYERS: u32 = 2;

impl PixelColors {
    fn new(device: &wgpu::Device, size: (u32, u32), layers: u32) -> Self {
        let layers = layers.max(MIN_PIXEL_LAYERS);
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("vector fill pixels"),
            size: wgpu::Extent3d {
                width: size.0.max(1),
                height: size.1.max(1),
                depth_or_array_layers: layers,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: PIXEL_COLORS,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });

        let points = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("vector ground points"),
                size: wgpu::Extent3d {
                    width: size.0.max(1),
                    height: size.1.max(1),
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: GROUND_POINTS,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&wgpu::TextureViewDescriptor::default());

        let depth = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("vector fill pixels depth"),
                size: wgpu::Extent3d {
                    width: size.0.max(1),
                    height: size.1.max(1),
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: crate::gpu::DEPTH,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            })
            .create_view(&wgpu::TextureViewDescriptor::default());

        Self {
            size,
            points,
            depth,
            point_uniforms: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("vector ground points"),
                size: size_of::<PointUniforms>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            point_group: None,
            array: texture.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2Array),
                ..Default::default()
            }),
            layers: (0..layers)
                .map(|layer| {
                    texture.create_view(&wgpu::TextureViewDescriptor {
                        dimension: Some(wgpu::TextureViewDimension::D2),
                        base_array_layer: layer,
                        array_layer_count: Some(1),
                        ..Default::default()
                    })
                })
                .collect(),
        }
    }

    /// Writes the ground points' uniforms (`center`: the camera center's coordinates in two parts) and makes their
    /// group again for another relief's depth (`ground`)
    fn prepare_points(
        &mut self,
        frame: &Frame,
        ground: &wgpu::TextureView,
        layout: &wgpu::BindGroupLayout,
        ((xh, xl), (yh, yl)): ((f32, f32), (f32, f32)),
    ) {
        frame.queue.write_buffer(
            &self.point_uniforms,
            0,
            bytemuck::bytes_of(&PointUniforms {
                center_hi: [xh, yh],
                center_lo: [xl, yl],
                inverse: crate::render::matrix(&frame.view.inverse),
                screen: [frame.canvas.0 as f32, frame.canvas.1 as f32, 0.0, 0.0],
            }),
        );
        if self.point_group.as_ref().is_none_or(|(bound, _)| bound != ground) {
            let group = frame.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("vector ground points"),
                layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: self.point_uniforms.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(ground),
                    },
                ],
            });

            self.point_group = Some((ground.clone(), group));
        }
    }
}

/// A fill sublayer's slot, as `vectors/fills.wgsl` reads it
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct FillSlot {
    center_hi: [f32; 2],
    center_lo: [f32; 2],
    pattern: [f32; 4],
    zoom: [f32; 4],
    translate: [f32; 4],
    inverse: [f32; 16],
    screen: [f32; 4],
    /// Its layer of the pixels' colors over the relief, -1 for none
    pixels: [f32; 4],
}

/// The attributes of a line piece: a piece's, then its bends
const PIECE_ATTRIBUTES: [wgpu::VertexAttribute; 4] =
    wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x2, 2 => Uint32, 3 => Float32x2];
const _: () = assert!(size_of::<TilePiece>() == 36);
/// The attributes of a fill's vertex, of a circle's point, of a block's vertex
const VERTEX_ATTRIBUTES: [wgpu::VertexAttribute; 4] =
    wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Uint32, 3 => Float32];
const POINT_ATTRIBUTES: [wgpu::VertexAttribute; 3] =
    wgpu::vertex_attr_array![0 => Float32x2, 2 => Float32x2, 1 => Uint32];
const BLOCK_ATTRIBUTES: [wgpu::VertexAttribute; 7] = wgpu::vertex_attr_array![
    0 => Float32x2, 1 => Float32x2, 2 => Uint32, 3 => Float32, 4 => Float32, 5 => Float32, 6 => Float32x2
];

/// The layout of a vector tile layer's group (3): a sublayer's uniforms (dynamic offset), the icon atlas, the relief's
/// ground depth (`Frame::ground_depth`)
fn sublayer_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("vector sublayer"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 3,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2Array,
                    multisampled: false,
                },
                count: None,
            },
        ],
    })
}

/// The layout of a tile's group (3) in the pass of its pixels' colors: its uniforms, the ground points, its triangles
/// and each square's range of them
fn pixels_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let texture = |binding, sample_type| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type,
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    };

    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("vector fill pixels"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            texture(1, wgpu::TextureSampleType::Uint),
            texture(2, wgpu::TextureSampleType::Uint),
            texture(3, wgpu::TextureSampleType::Uint),
        ],
    })
}

/// The layout of the ground points' group (1): their uniforms, the relief's depth
fn points_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("vector ground points"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
        ],
    })
}

/// The pipelines of the vector tile layers, made with the first: fills (flat, a shadow volume's two halves), lines
/// (opaque, through the stencil), circles, blocks (solid, a translucent layer's depth then colors)
pub struct Pipelines {
    /// Group 3: a sublayer's uniforms (dynamic offset), the icon atlas, the relief's ground depth
    layout: wgpu::BindGroupLayout,
    fill: [wgpu::RenderPipeline; 3],
    /// The flat one into the features' ids the effects read (`Layer::encode_ids`)
    fill_ids: wgpu::RenderPipeline,
    line: [wgpu::RenderPipeline; 2],
    circle: wgpu::RenderPipeline,
    /// The picking pass's lines and circles
    pick: [wgpu::RenderPipeline; 2],
    blocks: Clippable<Blocks>,
    /// The lit streets' glow at night, added
    glow: wgpu::RenderPipeline,
    /// The pixels' colors of a fill sublayer over the relief, a tile's box at a time; its tiles' group (3); the
    /// array bound while none is drawn
    pixels: [wgpu::RenderPipeline; 3],
    pixels_layout: wgpu::BindGroupLayout,
    no_pixels: wgpu::TextureView,
    /// The ground point under each pixel, a pass over the screen before the pixels' colors; its group (1)
    points: wgpu::RenderPipeline,
    points_layout: wgpu::BindGroupLayout,
    /// The parts of a tile's pieces over the relief, to sort them by (`sort`); through WebGPU only: the WebGL2
    /// fallback reads back on its main thread (frames of 7 to 17 ms as the tiles come), its lines drawn as they come
    #[cfg(not(feature = "webgl"))]
    parts: crate::render::layers::features::parts::PartsPipeline,
}

/// The pipelines of the blocks, which the clipping volume cuts
struct Blocks {
    /// Solid, a translucent sublayer's depth, then its colors
    draw: [wgpu::RenderPipeline; 3],
    /// The picking pass's
    pick: wgpu::RenderPipeline,
    /// Their depth alone, into a scene's depth (the sun's map, the camera's)
    depth: wgpu::RenderPipeline,
    /// Their lit windows at night, added on the faces drawn
    lights: wgpu::RenderPipeline,
}

impl Blocks {
    /// The blocks' pipelines, `clipped` cut by the clipping volume; `target` the frame's format and samples a pixel
    fn new(
        device: &wgpu::Device,
        (module, pipeline_layout): (&wgpu::ShaderModule, &wgpu::PipelineLayout),
        target: (wgpu::TextureFormat, u32),
        clipped: bool,
    ) -> Self {
        let buffers = [Some(wgpu::VertexBufferLayout {
            array_stride: size_of::<Block>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &BLOCK_ATTRIBUTES,
        })];
        let constants = [crate::render::clip_constant(clipped)];
        let block = |write: bool, compare, write_mask, picking: bool| {
            crate::render::pipeline_with(
                device,
                pipeline_layout,
                module,
                target,
                PipelineParts {
                    label: "vector blocks",
                    vertex: "vertex",
                    buffers: &buffers,
                    fragment: if picking { "fragment_pick" } else { "fragment" },
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    depth_stencil: wgpu::DepthStencilState {
                        format: crate::gpu::DEPTH,
                        depth_write_enabled: Some(write),
                        depth_compare: Some(compare),
                        stencil: wgpu::StencilState::default(),
                        bias: wgpu::DepthBiasState::default(),
                    },
                    write_mask,
                    pick: picking,
                },
                &constants,
            )
        };
        let less_equal = wgpu::CompareFunction::LessEqual;
        let lights = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("vector block lights"),
            layout: Some(pipeline_layout),
            vertex: wgpu::VertexState {
                module,
                entry_point: Some("vertex"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &buffers,
            },
            fragment: Some(wgpu::FragmentState {
                module,
                entry_point: Some("fragment_lights"),
                compilation_options: wgpu::PipelineCompilationOptions {
                    constants: &constants,
                    ..Default::default()
                },
                targets: &[Some(wgpu::ColorTargetState {
                    format: target.0,
                    blend: Some(crate::render::ADD),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(crate::render::lights_depth()),
            multisample: crate::render::multisample(target.1),
            multiview_mask: None,
            cache: None,
        });

        Self {
            draw: [
                block(true, less_equal, wgpu::ColorWrites::ALL, false),
                block(true, less_equal, wgpu::ColorWrites::empty(), false),
                block(false, wgpu::CompareFunction::Equal, wgpu::ColorWrites::ALL, false),
            ],
            pick: block(true, less_equal, wgpu::ColorWrites::ALL, true),
            depth: crate::render::depth_pipeline(
                device,
                pipeline_layout,
                (module, "vertex", "fragment_clip_depth", clipped),
                &buffers,
                wgpu::PrimitiveState::default(),
                wgpu::StencilState::default(),
            ),
            lights,
        }
    }
}

impl Pipelines {
    #[expect(
        clippy::too_many_lines,
        reason = "the pipelines of the four kinds of sublayer, one after the other"
    )]
    fn new(device: &wgpu::Device, shared: &Shared) -> Self {
        let layout = sublayer_layout(device);
        let pipeline_layout = shared.pipeline_layout(
            device,
            "vector tiles",
            &[&shared.overlay_layout, &shared.tile_features_layout, &layout],
        );
        let module = |label: &str, own: &str| {
            device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(label),
                source: wgpu::ShaderSource::Wgsl(
                    format!(
                        "{}\n{}\n{}\n{}\n{own}",
                        view::COMMON,
                        view::WGSL,
                        overlay::wgsl(),
                        features::wgsl(LAYOUT)
                    )
                    .into(),
                ),
            })
        };
        let fill_module = module("vector fills", include_str!("vectors/fills.wgsl"));
        let line_module = module(
            "vector lines",
            &format!(
                "{LINE_DECLARATIONS}{}{}",
                lines::WGSL,
                include_str!("vectors/lines.wgsl")
            ),
        );
        let circle_module = module("vector circles", include_str!("features/circles.wgsl"));
        // The blocks colored by their own values
        let block_module = module(
            "vector blocks",
            &format!(
                "@group(3) @binding(1) var icon_atlas: texture_2d<f32>;\n\
                 fn block_value(f: u32, own: f32) -> f32 {{ return own; }}\n\
                 fn block_landmark(f: u32) -> f32 {{ return style_texel(f, 5u).z; }}\n\
                 fn block_pattern_texel(t: vec2<i32>) -> vec4<f32> {{ return textureLoad(icon_atlas, t, 0); }}\n{}",
                include_str!("extrusions.wgsl")
            ),
        );
        let instances = |stride: usize, attributes| {
            [Some(wgpu::VertexBufferLayout {
                array_stride: stride as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes,
            })]
        };
        let vertices = |stride: usize, attributes| {
            [Some(wgpu::VertexBufferLayout {
                array_stride: stride as u64,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes,
            })]
        };
        let make = |module: &wgpu::ShaderModule, parts| {
            crate::render::pipeline(device, &pipeline_layout, module, shared.target(), parts)
        };
        let fill_buffers = vertices(size_of::<Vertex>(), &VERTEX_ATTRIBUTES);
        // `ids`: into the features' ids the effects read, else the frame
        let fill = |depth_stencil, write_mask, ids: bool| {
            make(
                &fill_module,
                PipelineParts {
                    label: "vector fills",
                    vertex: "vertex",
                    buffers: &fill_buffers,
                    fragment: if ids { "fragment_ids" } else { "fragment" },
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    depth_stencil,
                    write_mask,
                    pick: ids,
                },
            )
        };
        let (count, color) = fills::volume();
        let line_buffers = instances(size_of::<TilePiece>(), &PIECE_ATTRIBUTES);
        // `picking`: into the picking pass, else the frame
        let line = |stencil, picking: bool| {
            make(
                &line_module,
                PipelineParts {
                    label: "vector lines",
                    vertex: "vertex_bent",
                    buffers: &line_buffers,
                    fragment: if picking { "fragment_pick_bent" } else { "fragment_bent" },
                    topology: wgpu::PrimitiveTopology::TriangleStrip,
                    depth_stencil: crate::render::occluded(stencil),
                    write_mask: wgpu::ColorWrites::ALL,
                    pick: picking,
                },
            )
        };
        let circle_buffers = instances(size_of::<Point>(), &POINT_ATTRIBUTES);
        let circle = |picking: bool| {
            make(
                &circle_module,
                PipelineParts {
                    label: "vector circles",
                    vertex: "vertex",
                    buffers: &circle_buffers,
                    fragment: if picking { "fragment_pick" } else { "fragment" },
                    topology: wgpu::PrimitiveTopology::TriangleStrip,
                    depth_stencil: crate::render::occluded(wgpu::StencilState::default()),
                    write_mask: wgpu::ColorWrites::ALL,
                    pick: picking,
                },
            )
        };

        let glow = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("vector glow"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &line_module,
                entry_point: Some("vertex_bent"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &line_buffers,
            },
            fragment: Some(wgpu::FragmentState {
                module: &line_module,
                entry_point: Some("fragment_glow_bent"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: shared.format,
                    blend: Some(crate::render::ADD),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                ..Default::default()
            },
            depth_stencil: Some(crate::render::occluded(wgpu::StencilState::default())),
            multisample: shared.multisample(false),
            multiview_mask: None,
            cache: None,
        });

        let pixels_layout = pixels_layout(device);
        let [ground_state, front_state, back_state, inside_state] = pixel_states();
        let pixels_module = module("vector fill pixels", include_str!("vectors/pixels.wgsl"));
        let pixels_pipeline_layout = shared.pipeline_layout(
            device,
            "vector fill pixels",
            &[&shared.overlay_layout, &shared.tile_features_layout, &pixels_layout],
        );
        let pixels = [
            screen_pipeline(
                device,
                (&pixels_module, "fragment_mark"),
                &pixels_pipeline_layout,
                (PIXEL_COLORS, false),
                (front_state, Some(wgpu::Face::Back)),
            ),
            screen_pipeline(
                device,
                (&pixels_module, "fragment"),
                &pixels_pipeline_layout,
                (PIXEL_COLORS, true),
                (back_state, Some(wgpu::Face::Front)),
            ),
            screen_pipeline(
                device,
                (&pixels_module, "fragment"),
                &pixels_pipeline_layout,
                (PIXEL_COLORS, true),
                (inside_state, Some(wgpu::Face::Front)),
            ),
        ];
        let points_layout = points_layout(device);
        let points = screen_pipeline(
            device,
            (
                &device.create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some("vector ground points"),
                    source: wgpu::ShaderSource::Wgsl(
                        format!("{}\n{}", view::WGSL, include_str!("vectors/ground.wgsl")).into(),
                    ),
                }),
                "fragment",
            ),
            &shared.pipeline_layout(device, "vector ground points", &[&points_layout]),
            (GROUND_POINTS, true),
            (ground_state, None),
        );
        let for_blocks = (device.clone(), pipeline_layout.clone());
        let target = shared.target();
        let blocks = Clippable::new(move |clipped| {
            let (device, layout) = &for_blocks;

            Blocks::new(device, (&block_module, layout), target, clipped)
        });

        Self {
            glow,
            blocks,
            fill: [
                fill(crate::render::no_depth(), wgpu::ColorWrites::ALL, false),
                fill(count, wgpu::ColorWrites::empty(), false),
                fill(color, wgpu::ColorWrites::ALL, false),
            ],
            fill_ids: fill(crate::render::no_depth(), wgpu::ColorWrites::ALL, true),
            line: [line(wgpu::StencilState::default(), false), line(lines::once(), false)],
            circle: circle(false),
            pick: [line(wgpu::StencilState::default(), true), circle(true)],
            layout,
            pixels,
            pixels_layout,
            no_pixels: PixelColors::new(device, (1, 1), 1).array,
            points,
            points_layout,
            #[cfg(not(feature = "webgl"))]
            parts: crate::render::layers::features::parts::PartsPipeline::new(
                device,
                &line_module,
                &line_buffers,
                &shared.overlay_layout,
            ),
        }
    }

    /// The pipelines of the engine's vector tile layers, made with the first
    fn of(device: &wgpu::Device, shared: &Shared) -> Rc<Self> {
        shared
            .vectors
            .get_or_init(|| Rc::new(Self::new(device, shared)))
            .clone()
    }
}

/// A pipeline with no vertex buffer drawing into a target of `format` (`write`: its color written) and the depth and
/// stencil of the pixels' colors (`stencil`), the faces `cull` left out: the ground points' triangle over the screen
/// (`vectors/ground.wgsl`, the ground's depth with them), the two halves of a tile's box (`vectors/pixels.wgsl`)
fn screen_pipeline(
    device: &wgpu::Device,
    (module, fragment): (&wgpu::ShaderModule, &str),
    layout: &wgpu::PipelineLayout,
    (format, write): (wgpu::TextureFormat, bool),
    (stencil, cull): (wgpu::DepthStencilState, Option<wgpu::Face>),
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("vector fills over the relief"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module,
            entry_point: Some("vertex"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[],
        },
        fragment: Some(wgpu::FragmentState {
            module,
            entry_point: Some(fragment),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: None,
                write_mask: if write {
                    wgpu::ColorWrites::ALL
                } else {
                    wgpu::ColorWrites::empty()
                },
            })],
        }),
        primitive: wgpu::PrimitiveState {
            cull_mode: cull,
            ..Default::default()
        },
        depth_stencil: Some(stencil),
        multisample: crate::render::multisample(1),
        multiview_mask: None,
        cache: None,
    })
}

/// The depth and stencil states of the pixels' colors: the ground's depth written over the screen; a tile's box's faces
/// in front of the ground marking the stencil with the tile's number; its faces turned away behind the ground on the
/// pixels it marked, drawn (on all of them for the box holding the eye): only the tile holding a pixel's ground point
/// does its work there
fn pixel_states() -> [wgpu::DepthStencilState; 4] {
    let face = |compare, pass_op| wgpu::StencilFaceState {
        compare,
        fail_op: wgpu::StencilOperation::Keep,
        depth_fail_op: wgpu::StencilOperation::Keep,
        pass_op,
    };
    let state = |depth_compare, write: bool, (compare, pass_op)| {
        let face = face(compare, pass_op);

        wgpu::DepthStencilState {
            format: crate::gpu::DEPTH,
            depth_write_enabled: Some(write),
            depth_compare: Some(depth_compare),
            stencil: wgpu::StencilState {
                front: face,
                back: face,
                read_mask: 0xff,
                write_mask: 0xff,
            },
            bias: wgpu::DepthBiasState::default(),
        }
    };
    let keep = wgpu::StencilOperation::Keep;

    [
        state(
            wgpu::CompareFunction::Always,
            true,
            (wgpu::CompareFunction::Always, keep),
        ),
        state(
            wgpu::CompareFunction::Less,
            false,
            (wgpu::CompareFunction::Always, wgpu::StencilOperation::Replace),
        ),
        state(
            wgpu::CompareFunction::Greater,
            false,
            (wgpu::CompareFunction::Equal, keep),
        ),
        // The box holding the eye: its faces in front are behind the eye, none marks
        state(
            wgpu::CompareFunction::Greater,
            false,
            (wgpu::CompareFunction::Always, keep),
        ),
    ]
}

/// A layer of vector tiles drawn as geometry: its sublayers (the style layers), its tiles (by key), their uniforms
pub struct VectorLayer {
    sublayers: Vec<Sublayer>,
    tiles: BTreeMap<u32, Tile>,
    /// Tiles out of view kept on the GPU (`removeVectorTile` keeping them), with the frame they left in: shown again at
    /// once if the view comes back to them (a zoom out and in again), unloaded the least recent first past the map's
    /// memory budget (`Layer::unload`)
    parked: HashMap<u32, (Tile, u64)>,
    /// Its buildings' walls show their windows (`setFacades`)
    pub facades: bool,
    /// A raster layer draped on its buildings' roofs, or every face (`setDrape`)
    pub drape: Option<DrapeStyle>,
    pipelines: Rc<Pipelines>,
    /// A tile's pieces being sorted by their parts over the relief (`sort`)
    #[cfg(not(feature = "webgl"))]
    sorting: Option<sort::Sorting>,
    /// Per sublayer, a slot: its feature uniforms (`FeatureUniforms`)
    feature_slots: wgpu::Buffer,
    /// Per sublayer, two slots: what it draws (`LineSlot`, `FillSlot`…), then its fills' outlines (a `LineSlot`)
    sublayer_slots: wgpu::Buffer,
    /// Sublayers the slots hold, and their generation (the groups binding them made again when it changes)
    capacity: usize,
    generation: u64,
    /// Group 3, and the icon atlas and the relief's ground depth it binds
    group: Option<(Bound, wgpu::BindGroup)>,
    /// The camera's bearing this frame (degrees): the picking on the CPU undoes the translations anchored to the screen
    bearing: f64,
    /// This frame: drawn at all, in relief, per sublayer whether it shows and is translucent
    draw: bool,
    relief: bool,
    shows: Vec<(bool, bool)>,
    /// The fill sublayers of the last frame whose pixels' colors are drawn over the relief (colors of their own, no
    /// pattern: the relief's depth asked for), a layer of `pixel_colors` each once that depth is there
    varied: Vec<usize>,
    pixel_colors: Option<PixelColors>,
    /// The tiles whose box (their prisms') holds the eye this frame: their pixels' colors drawn with no mark
    eye_tiles: Vec<u32>,
}

/// A buffer of `slots` uniform slots
fn slots(device: &wgpu::Device, label: &str, slots: usize) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: slots as u64 * SLOT,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

/// The bytes of a slot holding `value`
fn slot<T: bytemuck::Pod>(value: &T) -> [u8; SLOT as usize] {
    let mut bytes = [0u8; SLOT as usize];
    let value = bytemuck::bytes_of(value);

    bytes[..value.len()].copy_from_slice(value);

    bytes
}

impl VectorLayer {
    /// An empty layer: no sublayer until `set_sublayers`, no tile until a tile comes
    pub fn new(device: &wgpu::Device, shared: &Shared) -> Self {
        let capacity = 64;

        Self {
            sublayers: Vec::new(),
            tiles: BTreeMap::new(),
            parked: HashMap::new(),
            facades: false,
            drape: None,
            pipelines: Pipelines::of(device, shared),
            #[cfg(not(feature = "webgl"))]
            sorting: None,
            feature_slots: slots(device, "vector features", capacity),
            sublayer_slots: slots(device, "vector sublayers", 2 * capacity),
            capacity,
            generation: 1,
            group: None,
            draw: false,
            bearing: 0.0,
            relief: false,
            shows: Vec::new(),
            varied: Vec::new(),
            pixel_colors: None,
            eye_tiles: Vec::new(),
        }
    }

    /// Per sublayer, whether it is raised (its polygons extruded into blocks)
    pub fn raised(&self) -> Vec<u8> {
        self.sublayers
            .iter()
            .map(|s| u8::from(s.kind == Kind::Extrusion))
            .collect()
    }

    /// The feature tables of one tile, or of all
    pub fn features(&mut self, key: Option<u32>) -> Vec<&mut features::Features> {
        match key {
            Some(key) => self.tiles.get_mut(&key).map(|t| &mut t.features).into_iter().collect(),
            None => self.tiles.values_mut().map(|t| &mut t.features).collect(),
        }
    }

    /// Room for the sublayers' slots: larger buffers (twice as large as needed) when they have none, the groups
    /// binding them made again
    fn reserve(&mut self, device: &wgpu::Device) {
        let n = self.sublayers.len();

        if n <= self.capacity {
            return;
        }
        self.capacity = 2 * n;
        self.feature_slots = slots(device, "vector features", self.capacity);
        self.sublayer_slots = slots(device, "vector sublayers", 2 * self.capacity);
        self.generation += 1;
        self.group = None;
    }

    /// Group 3: the sublayers' slots, the icon atlas and the relief's ground depth (empty ones without), made again
    /// when they change
    fn bind(&mut self, frame: &Frame) {
        let atlas = frame.icons.map(|i| i.view().clone());
        let ground = frame.ground_depth.cloned();
        let pixels = self.pixel_colors.as_ref().map(|p| p.array.clone());

        if self
            .group
            .as_ref()
            .is_some_and(|(bound, _)| *bound == (atlas.clone(), ground.clone(), pixels.clone()))
        {
            return;
        }

        let group = frame.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("vector sublayers"),
            layout: &self.pipelines.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &self.sublayer_slots,
                        offset: 0,
                        size: wgpu::BufferSize::new(SLOT),
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(atlas.as_ref().unwrap_or(&frame.shared.empty_icons)),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(ground.as_ref().unwrap_or(&frame.shared.empty_icons)),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(pixels.as_ref().unwrap_or(&self.pipelines.no_pixels)),
                },
            ],
        });

        self.group = Some(((atlas, ground, pixels), group));
    }

    /// The fill sublayers of colors of their own (no pattern) shown over the relief: their pixels' colors drawn before
    /// the frame (`offscreen`), each tile's triangles of them built on their first frame there, its group made and its
    /// uniforms written. True while they wait for the relief's depth (a frame asked)
    fn prepare_pixels(&mut self, frame: &Frame) -> bool {
        let zoom = frame.camera.zoom;
        self.varied = if self.relief {
            (0..self.sublayers.len())
                .filter(|&s| {
                    let sublayer = &self.sublayers[s];

                    sublayer.kind == Kind::Fill
                        && !sublayer.patterned
                        && sublayer.style.shows(zoom)
                        && self.tiles.values().any(|t| {
                            t.shown.0
                                && t.fill_ranges(s, true)[0].1 > t.fill_ranges(s, true)[0].0
                                && t.feature_ranges.get(s).is_some_and(|&r| t.features.colors_vary_in(r))
                        })
                })
                .collect()
        } else {
            Vec::new()
        };

        let Some(ground) = frame.ground_depth.filter(|_| !self.varied.is_empty()) else {
            self.pixel_colors = None;

            return !self.varied.is_empty();
        };

        if self
            .pixel_colors
            .as_ref()
            .is_none_or(|p| p.size != frame.canvas || p.layers.len() < self.varied.len())
        {
            self.pixel_colors = Some(PixelColors::new(frame.device, frame.canvas, self.varied.len() as u32));
        }

        let camera = frame.camera;
        let ((xh, xl), (yh, yl)) = (anchor::split(camera.center.x), anchor::split(camera.center.y));
        let layout = &self.pipelines.pixels_layout;
        let Some(target) = &mut self.pixel_colors else {
            return false;
        };

        target.prepare_points(frame, ground, &self.pipelines.points_layout, ((xh, xl), (yh, yl)));

        let points = target.points.clone();
        let (eye, altitude) = isard_core::view::camera::Camera::stand(frame.view, frame.view.eye);

        self.eye_tiles.clear();
        self.eye_tiles.extend(self.tiles.iter().filter_map(|(&key, t)| {
            let (min, max) = (t.grid.min, t.grid.min + DVec2::splat(t.grid.size));

            (t.shown.0 && eye.cmpge(min).all() && eye.cmple(max).all() && altitude <= t.heights.1).then_some(key)
        }));

        for tile in self.tiles.values_mut().filter(|t| t.shown.0) {
            for &s in &self.varied {
                let uniforms = size_of::<PixelUniforms>() as u64;
                let Some(relief) = tile.relief_fill((frame.device, frame.queue), s, uniforms) else {
                    continue;
                };
                let grid = &relief.grid;
                let ((gxh, gxl), (gyh, gyl)) = (anchor::split(grid.min.x), anchor::split(grid.min.y));

                frame.queue.write_buffer(
                    &relief.uniforms,
                    0,
                    bytemuck::bytes_of(&PixelUniforms {
                        center_hi: [xh, yh],
                        center_lo: [xl, yl],
                        grid_min: [gxh, gyh, gxl, gyl],
                        grid: [grid.size as f32, grid.cols as f32, grid.rows as f32, 0.0],
                    }),
                );
                if relief.group.as_ref().is_none_or(|(bound, _)| *bound != points) {
                    let view = |binding, view| wgpu::BindGroupEntry {
                        binding,
                        resource: wgpu::BindingResource::TextureView(view),
                    };
                    let group = frame.device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("vector fill pixels"),
                        layout,
                        entries: &[
                            wgpu::BindGroupEntry {
                                binding: 0,
                                resource: relief.uniforms.as_entire_binding(),
                            },
                            view(1, &points),
                            view(2, &relief.triangles),
                            view(3, &relief.squares),
                        ],
                    });

                    relief.group = Some((points.clone(), group));
                }
            }
        }

        false
    }

    /// Writes the sublayers' slots for this frame
    fn write_slots(&self, frame: &Frame) {
        let camera = frame.camera;
        let (width, height) = (camera.width, camera.height);
        let atlas = frame
            .icons
            .map_or((0, 0), crate::render::layers::symbols::IconAtlas::size);
        let atlas = [atlas.0 as f32, atlas.1 as f32, 0.0, 0.0];
        let whole = camera.zoom.floor();
        let ((xh, xl), (yh, yl)) = (anchor::split(camera.center.x), anchor::split(camera.center.y));
        let segments = if self.relief { RELIEF_SEGMENTS } else { 1 } as f32;
        let mut features = Vec::with_capacity(self.sublayers.len() * SLOT as usize);
        let mut own = Vec::with_capacity(2 * self.sublayers.len() * SLOT as usize);

        for (s, sublayer) in self.sublayers.iter().enumerate() {
            // The second color is a circle's stroke's, not the color at the end of the tile's zooms
            let zoom_colors = sublayer.kind != Kind::Circle;

            features.extend(slot(&FeatureUniforms::new(
                camera.zoom,
                frame.pixel_ratio,
                &sublayer.style,
                None,
                zoom_colors,
            )));

            let t = sublayer.ground_translation(camera.zoom, camera.bearing);
            let (tx, ty) = (t.x as f32, t.y as f32);
            let line = LineSlot {
                dash: sublayer.dash,
                params: [segments, f32::from(sublayer.cap.min(2)), 0.0, 0.0],
                joins: [f32::from(sublayer.join.min(2)), sublayer.miter_limit, tx, ty],
                atlas,
            };

            own.extend(match sublayer.kind {
                Kind::Line => slot(&line),
                Kind::Fill => slot(&FillSlot {
                    center_hi: [xh, yh],
                    center_lo: [xl, yl],
                    pattern: pattern_origin(camera.center, whole),
                    zoom: [
                        whole as f32,
                        (camera.zoom - whole) as f32,
                        f32::from(u8::from(self.relief)),
                        f32::from(u8::from(frame.ground_depth.is_some())),
                    ],
                    translate: [tx, ty, atlas[0], atlas[1]],
                    inverse: crate::render::matrix(&frame.view.inverse),
                    screen: [
                        (width * frame.pixel_ratio) as f32,
                        (height * frame.pixel_ratio) as f32,
                        0.0,
                        0.0,
                    ],
                    pixels: [
                        self.varied
                            .iter()
                            .position(|&v| v == s)
                            .filter(|_| self.pixel_colors.is_some())
                            .map_or(-1.0, |k| k as f32),
                        0.0,
                        0.0,
                        0.0,
                    ],
                }),
                // Facing the screen, no extra radius
                Kind::Circle => slot(&[0f32; 4]),
                Kind::Extrusion => slot(&BlockUniforms {
                    params: [f32::from(u8::from(self.facades)), 0.0, 0.0, frame.night],
                    pattern: pattern_origin(camera.center, whole),
                    zoom: [whole as f32, (camera.zoom - whole) as f32, atlas[0], atlas[1]],
                }),
            });
            // Its fills' outlines, as lines of the sublayer; a lit line sublayer's glow at night (its spread, its
            // strength)
            own.extend(slot(&if sublayer.kind == Kind::Line && sublayer.lit {
                LineSlot {
                    params: [segments, 1.0, (STREET_GLOW_PX * frame.pixel_ratio) as f32, 0.0],
                    atlas: [atlas[0], atlas[1], 0.55 * frame.night, 0.0],
                    ..line
                }
            } else {
                line
            }));
        }

        frame.queue.write_buffer(&self.feature_slots, 0, &features);
        frame.queue.write_buffer(&self.sublayer_slots, 0, &own);
    }

    /// Works out which tiles are in view (their fills, their lines, their blocks), builds the prisms on the first frame
    /// in relief, writes the tiles' anchors
    fn prepare_tiles(&mut self, frame: &Frame) {
        let view = frame.view;
        // On the tiles whose buildings show
        let drape = frame.drape.zip(self.drape);
        let relief = frame.relief;
        let volume = relief.is_some();
        let whole = relief.map_or((0.0, 0.0), |(_, exaggeration)| {
            let exaggeration = f64::from(exaggeration.max(1.0));
            let (bottom, top) = isard_core::mesh::shapes::prism_range(&view.body);

            (bottom * exaggeration, top * exaggeration)
        });
        let heights = anchor::heights(view, relief.map(|(_, e)| e));
        // The blocks stand on the relief, up to `MAX_HEIGHT` above it
        let raised = (
            heights.0,
            heights.1 + MAX_HEIGHT * view.vertical * f64::from(relief.map_or(1.0, |(_, e)| e)),
        );

        // The picking pass numbers the layer's features in turn, tile after tile (in view or not)
        let mut base = 0u32;

        for tile in self.tiles.values_mut() {
            tile.overlay.pick_base = base;
            base = base.wrapping_add(tile.features.count as u32);

            if volume && !tile.prism {
                tile.build_prisms(frame.device);
            }
            // The prisms reach from the ground's lowest to its highest over the tile, read again when the relief
            // loads more
            tile.heights = relief.map_or((0.0, 0.0), |(source, exaggeration)| {
                let generation = source.generation();
                let min = tile.grid.min;
                let ground = match tile.ground {
                    Some((read_at, ground)) if read_at == generation => ground,
                    _ => {
                        let ground = source.height_range(min, min + DVec2::splat(tile.grid.size));

                        tile.ground = Some((generation, ground));

                        ground
                    }
                };

                prism_heights(ground, exaggeration, tile.grid.size, view.body.radius, whole)
            });

            // The fills are drawn where they are (on no other copy of the world), the lines on the nearest copy
            let prism = (tile.heights.0 * view.vertical, tile.heights.1 * view.vertical);
            let fills = !pieces::squares_in_view(&tile.grid, view, prism, 0.0, 0.0, !volume).is_empty();
            let shift = anchor::shift(tile.origin, view);
            let lines = !pieces::squares_in_view(&tile.grid, view, heights, shift, 0.0, true).is_empty();
            let blocks = tile.block_ranges.iter().any(|r| r.1 > r.0)
                && !pieces::squares_in_view(&tile.grid, view, raised, shift, 0.0, true).is_empty();

            tile.shown = (fills, lines, blocks);
            if fills || lines || blocks {
                let pad = DVec2::splat(overlay::DRAPE_MARGIN);
                let max = tile.grid.min + DVec2::splat(tile.grid.size);

                tile.overlay.heights = tile.heights;
                tile.overlay.prepare_draped(
                    frame,
                    tile.origin,
                    (tile.grid.min - pad, max + pad),
                    drape.filter(|_| blocks),
                );
                tile.bind(frame.device, frame.shared, &self.feature_slots, self.generation);
            }
        }
    }

    #[cfg(not(feature = "webgl"))]
    /// Over the relief, sorts a tile's pieces by their parts (`sort`): the sorting under way taken in once read back,
    /// else one started for a tile whose lines show and whose relief changed since it was sorted; whether one is under
    /// way (a frame asked for)
    fn sort_pieces(&mut self, frame: &Frame) -> bool {
        let Some((source, _)) = frame.relief else {
            self.sorting = None;

            return false;
        };
        let generation = source.generation();

        if let Some(sorting) = &self.sorting {
            // The WebGL2 fallback maps its buffers when polled
            let _ = frame.device.poll(wgpu::PollType::Poll);
            if !sorting.finish(frame.queue, self.tiles.get_mut(&sorting.key())) {
                return true;
            }
            self.sorting = None;
        }

        let next = self.tiles.iter().find(|(_, t)| {
            t.shown.1 && t.pieces.size() > 0 && t.sorted.as_ref().is_none_or(|(at, _)| *at != generation)
        });

        self.sorting = next.and_then(|(&key, tile)| {
            sort::Sorting::start(
                (frame.device, frame.queue),
                &self.pipelines.parts,
                (key, tile),
                generation,
            )
        });

        self.sorting.is_some()
    }

    /// Draws the tiles of this frame with something of sublayer `s` to draw (`wants`), each with its groups bound for
    /// sublayer `s`'s slot (`outline`: its fills' outlines' slot), the view's too (the pass may have just begun)
    fn each_tile(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        (s, outline, view): (usize, bool, &wgpu::BindGroup),
        wants: impl Fn(&Tile) -> bool,
        mut draw: impl FnMut(&mut wgpu::RenderPass<'_>, &Tile),
    ) {
        let Some((_, group)) = &self.group else {
            return;
        };
        let feature_offset = s as u32 * SLOT as u32;
        let own_offset = (2 * s + usize::from(outline)) as u32 * SLOT as u32;

        pass.set_bind_group(0, view, &[]);
        pass.set_bind_group(3, group, &[own_offset]);
        for tile in self.tiles.values().filter(|t| wants(t)) {
            let Some((_, tile_group)) = &tile.group else {
                continue;
            };

            pass.set_bind_group(1, tile.overlay.group(), &[]);
            pass.set_bind_group(2, tile_group, &[feature_offset]);
            draw(pass, tile);
        }
    }

    /// Encodes the fills of sublayer `s`: flat, or a shadow volume over the relief
    fn encode_fills(&self, frame: &mut FramePass<'_>, s: usize, view: &wgpu::BindGroup) {
        if !self.has_fills(s) {
            return;
        }
        // A shadow volume counts from a clear stencil, and leaves it clear
        if self.relief {
            frame.clear_stencil();
        }
        let [flat, count, color] = &self.pipelines.fill;

        self.record_fills(frame.render(), (s, view), (flat, Some((count, color))));
    }

    /// Whether sublayer `s` has fills to draw this frame
    fn has_fills(&self, s: usize) -> bool {
        self.tiles.values().any(|t| {
            let [(first, end), ..] = t.fill_ranges(s, self.relief);

            t.shown.0 && end > first
        })
    }

    /// Records the fills of sublayer `s`: flat, or over the relief with a shadow volume's two halves (`volume`), from
    /// a clear stencil
    fn record_fills(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        (s, view): (usize, &wgpu::BindGroup),
        (flat, halves): (
            &wgpu::RenderPipeline,
            Option<(&wgpu::RenderPipeline, &wgpu::RenderPipeline)>,
        ),
    ) {
        let volume = self.relief;
        let ranges = |t: &Tile| Some(t.fill_ranges(s, volume)).filter(|r| t.shown.0 && r[0].1 > r[0].0);
        let wants = |tile: &Tile| ranges(tile).is_some();
        let draw = |pass: &mut wgpu::RenderPass<'_>, tile: &Tile| {
            let Some(ranges) = ranges(tile) else {
                return;
            };

            pass.set_vertex_buffer(0, tile.fill_vertices.slice(..));
            pass.set_index_buffer(tile.fill_indices.slice(..), wgpu::IndexFormat::Uint32);
            for (first, end) in ranges.into_iter().filter(|r| r.1 > r.0) {
                pass.draw_indexed(first..end, 0, 0..1);
            }
        };

        pass.set_stencil_reference(0);
        match halves.filter(|_| volume) {
            Some((count, color)) => {
                pass.set_pipeline(count);
                self.each_tile(pass, (s, false, view), wants, draw);
                pass.set_pipeline(color);
            }
            None => pass.set_pipeline(flat),
        }
        self.each_tile(pass, (s, false, view), wants, draw);
    }

    /// Encodes the lines of sublayer `s` (`outline`: a fill sublayer's outlines)
    fn encode_lines(&self, frame: &mut FramePass<'_>, (s, outline): (usize, bool), view: &wgpu::BindGroup) {
        if !self.tiles.values().any(|t| t.lines_shown(s).is_some()) {
            return;
        }

        // Translucent: each pixel blended once, across the tiles (the joins overlap, and the lines cut at a tile's
        // edge meet there)
        let translucent = self.shows.get(s).is_some_and(|&(_, t)| t);
        let reference = if translucent { frame.stencil_reference() } else { 0 };
        let pass = frame.render();

        pass.set_pipeline(&self.pipelines.line[usize::from(translucent)]);
        pass.set_stencil_reference(reference);
        self.record_lines(pass, (s, outline), view);
    }

    /// Records the lines of sublayer `s` (`outline`: a fill sublayer's outlines), the pipeline set
    fn record_lines(&self, pass: &mut wgpu::RenderPass<'_>, (s, outline): (usize, bool), view: &wgpu::BindGroup) {
        let segments = if self.relief { RELIEF_SEGMENTS } else { 1 };
        let stride = size_of::<TilePiece>() as u64;

        self.each_tile(
            pass,
            (s, outline, view),
            |tile| tile.lines_shown(s).is_some(),
            |pass, tile| {
                let Some((first, end)) = tile.lines_shown(s) else {
                    return;
                };

                // Over the relief, sorted by their parts: each bucket with the vertices of its parts, told by the
                // first vertex (`lines.wgsl`'s `PARTS_STRIDE`)
                let Some(buckets) = tile.sorted.as_ref().and_then(|(_, b)| b.get(s)).filter(|_| self.relief) else {
                    pass.set_vertex_buffer(0, tile.pieces.slice(u64::from(first) * stride..u64::from(end) * stride));
                    pass.draw(0..2 * (segments + 1), 0..end - first);

                    return;
                };

                for (&parts, &(start, count)) in isard_core::mesh::vector_tiles::BUCKETS.iter().zip(buckets) {
                    if count > 0 {
                        let at = u64::from(start) * stride;

                        pass.set_vertex_buffer(0, tile.pieces.slice(at..at + u64::from(count) * stride));
                        pass.draw(
                            parts * lines::PARTS_STRIDE..parts * lines::PARTS_STRIDE + 2 * (parts + 1),
                            0..count,
                        );
                    }
                }
            },
        );
    }

    /// Encodes the circles of sublayer `s`, facing the screen
    fn encode_circles(&self, frame: &mut FramePass<'_>, s: usize, view: &wgpu::BindGroup) {
        if !self.tiles.values().any(|t| t.circles_shown(s).is_some()) {
            return;
        }

        let pass = frame.render();

        pass.set_pipeline(&self.pipelines.circle);
        self.record_circles(pass, s, view);
    }

    /// Records the circles of sublayer `s`, the pipeline set
    fn record_circles(&self, pass: &mut wgpu::RenderPass<'_>, s: usize, view: &wgpu::BindGroup) {
        let stride = size_of::<Point>() as u64;

        self.each_tile(
            pass,
            (s, false, view),
            |tile| tile.circles_shown(s).is_some(),
            |pass, tile| {
                if let Some((first, end)) = tile.circles_shown(s) {
                    pass.set_vertex_buffer(0, tile.points.slice(u64::from(first) * stride..u64::from(end) * stride));
                    pass.draw(0..4, 0..end - first);
                }
            },
        );
    }

    /// Encodes the blocks of a raised sublayer `s`: they hide one another and what is drawn after them; translucent,
    /// the depth first, so that each pixel shows its nearest face only
    fn encode_blocks(&self, frame: &mut FramePass<'_>, s: usize, encode: &Encode) {
        let view = encode.view_group;

        if !self.tiles.values().any(|t| t.blocks_shown(s).is_some()) {
            return;
        }

        let translucent = self.shows.get(s).is_some_and(|&(_, t)| t);
        let pass = frame.render();
        let blocks = self.pipelines.blocks.get(encode.clipped);

        if translucent {
            pass.set_pipeline(&blocks.draw[1]);
            self.record_blocks(pass, s, view);
            pass.set_pipeline(&blocks.draw[2]);
        } else {
            pass.set_pipeline(&blocks.draw[0]);
        }
        self.record_blocks(pass, s, view);
    }

    /// Records the blocks of a raised sublayer `s`, the pipeline set
    fn record_blocks(&self, pass: &mut wgpu::RenderPass<'_>, s: usize, view: &wgpu::BindGroup) {
        self.each_tile(
            pass,
            (s, false, view),
            |tile| tile.blocks_shown(s).is_some(),
            |pass, tile| {
                if let Some((first, end)) = tile.blocks_shown(s) {
                    pass.set_vertex_buffer(0, tile.blocks.slice(..));
                    pass.set_index_buffer(tile.block_indices.slice(..), wgpu::IndexFormat::Uint32);
                    pass.draw_indexed(first..end, 0, 0..1);
                }
            },
        );
    }
}

impl Layer for VectorLayer {
    fn drape(&self) -> Option<u32> {
        self.drape.map(|d| d.raster)
    }

    fn held(&self) -> usize {
        self.tiles
            .values()
            .chain(self.parked.values().map(|(tile, _)| tile))
            .map(Tile::bytes)
            .sum()
    }

    fn unloadable(&self, _frame: u64, layer: usize, out: &mut Vec<Unloadable<(usize, usize)>>) {
        out.extend(
            self.parked
                .iter()
                .map(|(&key, (tile, left))| (*left, tile.bytes(), (layer, key as usize))),
        );
    }

    fn unload(&mut self, tile: usize) {
        self.parked.remove(&(tile as u32));
    }

    fn prepare(&mut self, frame: &Frame) -> bool {
        let zoom = frame.camera.zoom;

        self.draw = !self.tiles.is_empty() && self.sublayers.iter().any(|s| s.style.shows(zoom));
        if !self.draw {
            return false;
        }

        self.relief = frame.relief.is_some();
        self.bearing = frame.camera.bearing;
        self.reserve(frame.device);
        self.prepare_tiles(frame);
        self.shows = self
            .sublayers
            .iter()
            .enumerate()
            .map(|(s, sublayer)| {
                let shows = sublayer.style.shows(zoom);
                // A translucent color too (a feature's at either end of its tile's zooms): what overlaps shows through
                let translucent = shows
                    && matches!(sublayer.kind, Kind::Line | Kind::Fill | Kind::Extrusion)
                    && (sublayer.style.translucent() || self.tiles.values().any(|t| t.translucent(s)));

                (shows, translucent)
            })
            .collect();

        let waits = self.prepare_pixels(frame);
        // Through WebGPU, its lines over the relief sorted by their parts
        #[cfg(not(feature = "webgl"))]
        let sorting = self.sort_pieces(frame);
        #[cfg(feature = "webgl")]
        let sorting = false;

        self.bind(frame);
        self.write_slots(frame);

        waits || sorting
    }

    fn offscreen(&self, encoder: &mut wgpu::CommandEncoder, encode: &Encode, times: &mut PassTimes<'_, '_>) {
        let Some(target) = &self.pixel_colors else {
            return;
        };
        let Some((_, point_group)) = &target.point_group else {
            return;
        };

        // The ground point under each pixel, once for all the tiles and sublayers
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("vector ground points"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.points,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &target.depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(0),
                        store: wgpu::StoreOp::Store,
                    }),
                }),
                timestamp_writes: times.render(),
                ..Default::default()
            });

            pass.set_pipeline(&self.pipelines.points);
            pass.set_bind_group(0, encode.view_group, &[]);
            pass.set_bind_group(1, point_group, &[]);
            pass.draw(0..3, 0..1);
        }
        for (&s, view) in self.varied.iter().zip(&target.layers) {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("vector fill pixels"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &target.depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(0),
                        store: wgpu::StoreOp::Store,
                    }),
                }),
                timestamp_writes: times.render(),
                ..Default::default()
            });
            let feature_offset = s as u32 * SLOT as u32;
            let [mark, color, inside] = &self.pipelines.pixels;

            pass.set_bind_group(0, encode.view_group, &[]);
            for (n, (key, tile)) in self.tiles.iter().filter(|(_, t)| t.shown.0).enumerate() {
                let (Some((_, tile_group)), Some(Some(relief))) = (&tile.group, tile.relief_fills.get(s)) else {
                    continue;
                };
                let Some((_, group)) = &relief.group else {
                    continue;
                };

                pass.set_bind_group(1, tile.overlay.group(), &[]);
                pass.set_bind_group(2, tile_group, &[feature_offset]);
                pass.set_bind_group(3, group, &[]);
                // Its box's faces in front of the ground mark its pixels, its faces behind them draw there
                if self.eye_tiles.contains(key) {
                    pass.set_pipeline(inside);
                } else {
                    pass.set_stencil_reference((n % 255 + 1) as u32);
                    pass.set_pipeline(mark);
                    pass.draw(0..36, 0..1);
                    pass.set_pipeline(color);
                }
                pass.draw(0..36, 0..1);
            }
        }
    }

    fn encode(&self, frame: &mut FramePass<'_>, encode: &Encode) {
        if !self.draw {
            return;
        }

        let view = encode.view_group;

        for (s, sublayer) in self.sublayers.iter().enumerate() {
            if !self.shows.get(s).is_some_and(|&(shows, _)| shows) {
                continue;
            }
            match sublayer.kind {
                Kind::Fill => {
                    self.encode_fills(frame, s, view);
                    // Its outlines (`fill-outline-color`), as lines of the sublayer
                    self.encode_lines(frame, (s, true), view);
                }
                Kind::Line => self.encode_lines(frame, (s, false), view),
                Kind::Extrusion => self.encode_blocks(frame, s, encode),
                Kind::Circle => self.encode_circles(frame, s, view),
            }
        }
    }

    fn pickable(&self) -> bool {
        self.draw
    }

    fn encode_lights(&self, pass: &mut wgpu::RenderPass<'_>, encode: &Encode, _night: f32) {
        if !self.draw {
            return;
        }

        for (s, sublayer) in self.sublayers.iter().enumerate() {
            if !self.shows.get(s).is_some_and(|&(shows, _)| shows) {
                continue;
            }
            match sublayer.kind {
                Kind::Extrusion => {
                    pass.set_pipeline(&self.pipelines.blocks.get(encode.clipped).lights);
                    self.record_blocks(pass, s, encode.view_group);
                }
                // Its glow's slot is its outlines'
                Kind::Line if sublayer.lit => {
                    pass.set_pipeline(&self.pipelines.glow);
                    self.record_lines(pass, (s, true), encode.view_group);
                }
                _ => {}
            }
        }
    }

    fn solid(&self) -> bool {
        self.sublayers.iter().any(|s| s.kind == Kind::Extrusion)
    }

    fn wants_ground_depth(&self, zoom: f64) -> bool {
        !self.varied.is_empty()
            || self
                .sublayers
                .iter()
                .any(|s| s.kind == Kind::Fill && s.patterned && s.style.shows(zoom))
    }

    fn encode_depth(&self, pass: &mut wgpu::RenderPass<'_>, encode: &Encode) {
        if !self.draw {
            return;
        }

        for (s, sublayer) in self.sublayers.iter().enumerate() {
            if sublayer.kind == Kind::Extrusion && self.shows.get(s).is_some_and(|&(shows, _)| shows) {
                pass.set_pipeline(&self.pipelines.blocks.get(encode.clipped).depth);
                self.record_blocks(pass, s, encode.view_group);
            }
        }
    }

    /// Its fills too on flat ground, under their outlines: the picking tests them on the CPU (`pick_ground`), the
    /// effects read them. Over the relief, the shadow volume colors a pixel from whichever prism's face it meets first,
    /// a neighbour's at times: their ids would be as wrong, their outlines alone are drawn
    fn encode_ids(&self, pass: &mut wgpu::RenderPass<'_>, encode: &Encode) {
        if self.draw && !self.relief {
            for (s, sublayer) in self.sublayers.iter().enumerate() {
                if sublayer.kind == Kind::Fill
                    && self.shows.get(s).is_some_and(|&(shows, _)| shows)
                    && self.has_fills(s)
                {
                    self.record_fills(pass, (s, encode.view_group), (&self.pipelines.fill_ids, None));
                }
            }
        }
        self.encode_pick(pass, encode);
    }

    /// Its lines (a fill sublayer's outlines), circles and blocks; its fills are picked on the CPU (`pick_ground`)
    fn encode_pick(&self, pass: &mut wgpu::RenderPass<'_>, encode: &Encode) {
        if !self.draw {
            return;
        }

        let view = encode.view_group;

        for (s, sublayer) in self.sublayers.iter().enumerate() {
            if !self.shows.get(s).is_some_and(|&(shows, _)| shows) {
                continue;
            }
            match sublayer.kind {
                Kind::Fill | Kind::Line => {
                    pass.set_pipeline(&self.pipelines.pick[0]);
                    self.record_lines(pass, (s, sublayer.kind == Kind::Fill), view);
                }
                Kind::Circle => {
                    pass.set_pipeline(&self.pipelines.pick[1]);
                    self.record_circles(pass, s, view);
                }
                Kind::Extrusion => {
                    pass.set_pipeline(&self.pipelines.blocks.get(encode.clipped).pick);
                    self.record_blocks(pass, s, view);
                }
            }
        }
    }

    fn pick_ground(&self, m: DVec2, zoom: f64) -> Option<u32> {
        // The highest sublayer first, the last polygon drawn in it on top
        for (s, sublayer) in self.sublayers.iter().enumerate().rev() {
            if sublayer.kind != Kind::Fill || !sublayer.style.shows(zoom) {
                continue;
            }

            let at = sublayer.untranslated(m, zoom, self.bearing);
            let mut first = 0u32;

            for tile in self.tiles.values() {
                let base = first;

                first = first.wrapping_add(tile.features.count as u32);

                let Some(part) = tile.fill_parts.get(s) else {
                    continue;
                };
                let polygons = tile.polygons.as_polygons();
                let hit = tile.picks[part.clone()].iter().rev().find(|p| p.holds(&polygons, at));

                if let Some(p) = hit
                    && (p.feature as usize) < tile.features.count
                {
                    return Some(base.wrapping_add(p.feature));
                }
            }
        }

        None
    }
}

/// A tile's grid of one square over the extent `min`..`max`
fn tile_grid(min: DVec2, max: DVec2) -> Grid {
    let size = (max - min).max_element();

    Grid {
        min,
        size: if size > 0.0 { size } else { EMPTY_SIZE },
        cols: 1,
        rows: 1,
    }
}
