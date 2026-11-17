//! Fill layer: polygons (holes included) filled per feature (color, or a value through the layer's ramp), with a layer
//! opacity: basins, veils, flood areas, a mask with a hole over the rest of the world.
//!
//! On flat ground the triangles (`isard_core::mesh::shapes`) are drawn as they are. Over the relief a fill must lie on the
//! ground, hills and valleys alike, at any size: it is drawn as a shadow volume. Each polygon becomes a prism from below
//! the lowest ground to above the highest; the faces of the prisms that lie behind the ground are counted in the stencil
//! (z-fail: back faces add, front faces subtract), which leaves a count on exactly the ground inside a prism; the prisms
//! are then drawn once more, coloring the counted pixels and clearing the count. The cost is a few full-screen passes
//! at worst, whatever the relief, and the edges are exact to the pixel.
//!
//! The count says that a pixel's ground lies in a prism, not in which: the first face drawn over it would color it, a
//! neighbour's wall at times in a tilted view. Features of colors of their own (`Features::varied_colors`), or their
//! ids read by an effect, take their pixel's feature from a pass over the screen before the frame's (`offscreen`): the
//! ground point under each pixel (the relief's depth, `Frame::ground_depth`) is found in its square of the grid, then
//! tested against that square's triangles from the last drawn back (`fills.wgsl`'s `fragment_pixel_feature`): as on
//! flat ground, the last polygon drawn on top, the polygons disjoint or overlapping, whatever the relief's height.

//! The triangles are cut along a grid fine enough for the layer (`isard_core::mesh::shapes::square_for`) and sorted by square,
//! their order kept within a square (triangles of different squares never overlap): only the squares in view are
//! drawn, flat or in relief. On flat ground only the top cap is built and uploaded; the prism is, from the polygons
//! the layer keeps, on its first frame in relief.

use super::lines::buffer;
use crate::engine::Engine;
use crate::gpu::js;
use crate::layer::{Encode, Frame, FramePass, Layer, PassTimes};
use crate::render::layers::features::{self, Features};
use crate::render::{Shared, shared::table, shared::view};
use glam::DVec2;
use isard_core::mesh::pieces::{self, Grid, Visible};
use isard_core::mesh::shapes::{self, Mesh, OwnedPolygons, Pick, Polygons, Vertex, picks_of, prism_range};
use isard_core::mesh::vector_layer::prism_heights;
use isard_core::style::Layout;
use std::rc::Rc;
use wasm_bindgen::prelude::*;

/// The attributes of a vertex: its position in two parts, its feature, its level
const ATTRIBUTES: [wgpu::VertexAttribute; 4] =
    wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Uint32, 3 => Float32];
const _: () = assert!(size_of::<Vertex>() == 24);
/// Texels of a triangle in the triangles' table (`fills.wgsl`'s `fill_triangles`): its three corners, its feature
const TRIANGLE_TEXELS: usize = 2;

/// The tables the pixels' features' pass reads (in relief): the top cap's triangles (`TRIANGLE_TEXELS` each: its
/// corners against their square's north-west corner as f32 bits, a, b in the first, c and its feature in the second)
/// in the cap's order, sorted by square and the painter's within one; and each square's first triangle and its end
/// (`top`: each square's first index in the cap, with the end, along `grid`)
pub(in crate::render) fn triangle_tables(mesh: &Mesh, top: &[u32], grid: &Grid) -> (Vec<[u32; 4]>, Vec<[u32; 2]>) {
    let first = top.first().copied().unwrap_or(0);
    let mut triangles = Vec::new();

    for (square, w) in (0u32..).zip(top.windows(2)) {
        let origin = grid.min + grid.corner(square);
        let cap = mesh.indices.get(w[0] as usize..w[1] as usize).unwrap_or_default();
        let corner = |i: u32| {
            let at = mesh.vertices.get(i as usize).map_or(origin, Vertex::position) - origin;

            [(at.x as f32).to_bits(), (at.y as f32).to_bits()]
        };

        triangles.extend(
            cap.as_chunks::<3>()
                .0
                .iter()
                .flat_map(|&[a, b, c]| -> [[u32; 4]; TRIANGLE_TEXELS] {
                    let feature = mesh.vertices.get(a as usize).map_or(u32::MAX, |v| v.feature);
                    let ([ax, ay], [bx, by], [cx, cy]) = (corner(a), corner(b), corner(c));

                    [[ax, ay, bx, by], [cx, cy, feature, 0]]
                }),
        );
    }

    let squares = top
        .windows(2)
        .map(|w| [(w[0] - first) / 3, (w[1] - first) / 3])
        .collect();

    (triangles, squares)
}

/// The layer's own uniforms, as `fills.wgsl` reads them
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct FillUniforms {
    center_hi: [f32; 2],
    center_lo: [f32; 2],
    heights: [f32; 4],
    /// Clip space to the local frame, the canvas (device pixels): a pixel's ground from the relief's depth
    inverse: [f32; 16],
    screen: [f32; 4],
    /// The grid the triangles are sorted by: its north-west corner in two parts (hi, lo), the side of a square, its
    /// columns and rows
    grid_min: [f32; 4],
    grid: [f32; 4],
}

/// The depth and stencil of the two halves of a shadow volume: the faces of the prisms behind the ground counted in the
/// stencil (z-fail, back faces add, front faces subtract), then the counted ground colored once per pixel, the count
/// cleared on the way (a clear stencil before, `FramePass::clear_stencil`, a clear one after)
pub fn volume() -> (wgpu::DepthStencilState, wgpu::DepthStencilState) {
    let face = |compare, depth_fail_op, pass_op| wgpu::StencilFaceState {
        compare,
        fail_op: pass_op,
        depth_fail_op,
        pass_op,
    };
    let stencil = |front, back| wgpu::StencilState {
        front,
        back,
        read_mask: 0xff,
        write_mask: 0xff,
    };
    let keep = wgpu::StencilOperation::Keep;
    let zero = wgpu::StencilOperation::Zero;
    let count = wgpu::DepthStencilState {
        format: crate::gpu::DEPTH,
        depth_write_enabled: Some(false),
        depth_compare: Some(wgpu::CompareFunction::Less),
        stencil: stencil(
            face(
                wgpu::CompareFunction::Always,
                wgpu::StencilOperation::DecrementWrap,
                keep,
            ),
            face(
                wgpu::CompareFunction::Always,
                wgpu::StencilOperation::IncrementWrap,
                keep,
            ),
        ),
        bias: wgpu::DepthBiasState::default(),
    };
    let colored = face(wgpu::CompareFunction::NotEqual, zero, zero);
    let color = wgpu::DepthStencilState {
        stencil: stencil(colored, colored),
        ..crate::render::no_depth()
    };

    (count, color)
}

/// The pipelines of the fill layers, made with the first: flat, and the two halves of a shadow volume
pub struct Pipelines {
    /// Group 1: the layer's uniforms, the relief's depth, each pixel's feature
    layout: wgpu::BindGroupLayout,
    /// The triangles as they are, on flat ground
    flat: wgpu::RenderPipeline,
    /// The faces of the prisms behind the ground counted in the stencil (z-fail, back faces add, front faces subtract)
    count: wgpu::RenderPipeline,
    /// The counted ground colored once per pixel, the count cleared on the way: from the face drawn, or from the
    /// pixel's feature
    color: wgpu::RenderPipeline,
    color_varied: wgpu::RenderPipeline,
    /// Each pixel's feature over the relief (`PIXEL_FEATURES`), over the screen: the last triangle of its square holding
    /// its ground point
    feature: wgpu::RenderPipeline,
    /// Into the features' ids the effects read (`render::PICK_FORMAT`, single sampled, not blended): flat, and over the
    /// relief the count then the pixel's feature
    ids: wgpu::RenderPipeline,
    ids_count: wgpu::RenderPipeline,
    ids_varied: wgpu::RenderPipeline,
    /// Group 1's textures while none is drawn
    no_ground: wgpu::TextureView,
    no_features: wgpu::TextureView,
}

/// The layer's tables (group 1): each square's prism heights (`Rg32Float`, written as the relief loads), and in relief
/// the top cap's triangles and each square's range of them (`triangle_tables`)
struct Tables {
    heights: wgpu::Texture,
    heights_view: wgpu::TextureView,
    triangles: wgpu::TextureView,
    squares: wgpu::TextureView,
}

impl Tables {
    /// The tables of `squares` squares and of the `triangles` and `ranges` given (`triangle_tables`)
    fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        squares: usize,
        (triangles, ranges): (&[[u32; 4]], &[[u32; 2]]),
    ) -> Result<Self, String> {
        let heights = table::texture(device, "fill heights", wgpu::TextureFormat::Rg32Float, squares)?;
        let (triangles, squares) = triangle_views(device, queue, (triangles, ranges))?;

        Ok(Self {
            heights_view: heights.create_view(&wgpu::TextureViewDescriptor::default()),
            heights,
            triangles,
            squares,
        })
    }
}

/// Each pixel's feature over the relief: its number + 1, 0 for none
const PIXEL_FEATURES: wgpu::TextureFormat = wgpu::TextureFormat::R32Uint;

/// A pipeline's target: the picking's format, single sampled (`Ids`); the frame's
#[derive(Clone, Copy, PartialEq)]
enum Target {
    Frame,
    Ids,
}

impl Pipelines {
    fn new(device: &wgpu::Device, shared: &Shared) -> Self {
        let layout = group_layout(device);
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("fills"),
            source: wgpu::ShaderSource::Wgsl(
                format!(
                    "{}\n{}\n{}",
                    view::WGSL,
                    features::wgsl(Layout::FILL),
                    include_str!("fills.wgsl")
                )
                .into(),
            ),
        });
        let pipeline_layout = shared.pipeline_layout(device, "fills", &[&layout, &shared.features_layout]);
        let pipeline = |depth_stencil: wgpu::DepthStencilState, write_mask, (fragment, target): (&str, Target)| {
            let (format, blend, samples) = match target {
                Target::Frame => (shared.format, Some(crate::render::BLEND), shared.samples),
                Target::Ids => (crate::render::PICK_FORMAT, None, 1),
            };

            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("fills"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vertex"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: size_of::<Vertex>() as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &ATTRIBUTES,
                    })],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(fragment),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend,
                        write_mask,
                    })],
                }),
                // Both faces: the volume counts them apart
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: Some(depth_stencil),
                multisample: crate::render::multisample(samples),
                multiview_mask: None,
                cache: None,
            })
        };
        let feature = screen_pipeline(device, &module, &pipeline_layout);
        let (count, color) = volume();
        let all = wgpu::ColorWrites::ALL;
        Self {
            flat: pipeline(crate::render::no_depth(), all, ("fragment", Target::Frame)),
            count: pipeline(count.clone(), wgpu::ColorWrites::empty(), ("fragment", Target::Frame)),
            color: pipeline(color.clone(), all, ("fragment", Target::Frame)),
            color_varied: pipeline(color.clone(), all, ("fragment_varied", Target::Frame)),
            feature,
            ids: pipeline(crate::render::no_depth(), all, ("fragment_ids", Target::Ids)),
            ids_count: pipeline(count, wgpu::ColorWrites::empty(), ("fragment_ids", Target::Ids)),
            ids_varied: pipeline(color, all, ("fragment_ids_varied", Target::Ids)),
            no_ground: blank(device, "fills, no ground", wgpu::TextureFormat::Rgba8Unorm),
            no_features: blank(device, "fills, no features", PIXEL_FEATURES),
            layout,
        }
    }

    /// The pipelines of the engine's fill layers, made with the first
    fn of(device: &wgpu::Device, shared: &Shared) -> Rc<Self> {
        shared.fills.get_or_init(|| Rc::new(Self::new(device, shared))).clone()
    }

    /// The layer's group (1): its uniforms, the relief's depth and the pixels' features (stand-ins without them), its
    /// tables
    fn group(
        &self,
        device: &wgpu::Device,
        uniforms: &wgpu::Buffer,
        textures: Option<(&wgpu::TextureView, &wgpu::TextureView)>,
        tables: &Tables,
    ) -> wgpu::BindGroup {
        let (ground, features) = textures.unwrap_or((&self.no_ground, &self.no_features));

        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("fills"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniforms.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(ground),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(features),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&tables.heights_view),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(&tables.triangles),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::TextureView(&tables.squares),
                },
            ],
        })
    }
}

/// The tables of `triangle_tables` uploaded: the triangles (`Rgba32Uint`), each square's range of them (`Rg32Uint`)
///
/// # Errors
///
/// When a table passes the GPU's largest texture
pub(in crate::render) fn triangle_views(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    (triangles, ranges): (&[[u32; 4]], &[[u32; 2]]),
) -> Result<(wgpu::TextureView, wgpu::TextureView), String> {
    let table_of = |label, format, bytes: &[u8], entries: usize| -> Result<wgpu::TextureView, String> {
        let texture = table::texture(device, label, format, entries)?;

        table::write(queue, &texture, bytes);

        Ok(texture.create_view(&wgpu::TextureViewDescriptor::default()))
    };

    Ok((
        table_of(
            "fill triangles",
            wgpu::TextureFormat::Rgba32Uint,
            bytemuck::cast_slice(triangles),
            triangles.len(),
        )?,
        table_of(
            "fill squares",
            wgpu::TextureFormat::Rg32Uint,
            bytemuck::cast_slice(ranges),
            ranges.len(),
        )?,
    ))
}

/// The pipeline of each pixel's feature over the relief: a triangle over the screen, no depth
fn screen_pipeline(
    device: &wgpu::Device,
    module: &wgpu::ShaderModule,
    layout: &wgpu::PipelineLayout,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("fills, pixel features"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module,
            entry_point: Some("vertex_screen"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[],
        },
        fragment: Some(wgpu::FragmentState {
            module,
            entry_point: Some("fragment_pixel_feature"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(PIXEL_FEATURES.into())],
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: crate::render::multisample(1),
        multiview_mask: None,
        cache: None,
    })
}

/// The layout of a fill layer's group (1): its uniforms, the relief's depth, the pixels' features, its squares' heights,
/// its triangles and each square's range of them
fn group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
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
        label: Some("fills"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: crate::render::UNIFORM_STAGES,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            texture(1, wgpu::TextureSampleType::Float { filterable: false }),
            texture(2, wgpu::TextureSampleType::Uint),
            table::layout_entry(3),
            texture(4, wgpu::TextureSampleType::Uint),
            texture(5, wgpu::TextureSampleType::Uint),
        ],
    })
}

/// A texture of one pixel, nothing in it: a group's stand-in
fn blank(device: &wgpu::Device, label: &str, format: wgpu::TextureFormat) -> wgpu::TextureView {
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

/// Each pixel's feature over the relief (`PIXEL_FEATURES`), at the canvas's size
struct PixelFeatures {
    size: (u32, u32),
    color: wgpu::TextureView,
    /// The layer's group for their own pass: the relief's depth, not the pixels' features they write
    group: Option<wgpu::BindGroup>,
}

impl PixelFeatures {
    fn new(device: &wgpu::Device, size: (u32, u32)) -> Self {
        let color = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("fills, pixel features"),
                size: wgpu::Extent3d {
                    width: size.0.max(1),
                    height: size.1.max(1),
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: PIXEL_FEATURES,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&wgpu::TextureViewDescriptor::default());

        Self {
            size,
            color,
            group: None,
        }
    }
}

/// A fill layer: its triangles sorted by grid square (the top cap, then the prism's bottom cap and walls once in relief)
pub struct FillLayer {
    /// Per-feature style (color, values) and visibility
    pub features: Features,
    pipelines: Rc<Pipelines>,
    uniforms: wgpu::Buffer,
    /// Group 1: the uniforms, and the relief's depth and the pixels' features while they are drawn (`prepare_varied`)
    group: wgpu::BindGroup,
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    /// Index count of the top cap
    all: u32,
    /// The polygons: the prism is built from them in relief, the picking will test them
    polygons: OwnedPolygons,
    picks: Vec<Pick>,
    /// The side of the squares the triangles are cut along (`shapes::square_for`)
    square: f64,
    /// The prism (the bottom cap and the walls) is uploaded with the top cap: since the first frame in relief
    prism: bool,
    /// The grid the triangles are sorted by, and the first index of each square in the top cap and in the rest (the
    /// bottom cap and the walls, empty without the prism), with the ends
    grid: Grid,
    top_start: Vec<u32>,
    rest_start: Vec<u32>,
    /// The squares in view, kept from frame to frame
    visible: Visible,
    /// Its tables: each square's prism heights, the top cap's triangles and their ranges by square (in relief); the
    /// bottom and top of each square's prisms (metres) as written, held to the ground under it, and the ground's range
    /// under each square, by the relief's generation it was read at
    tables: Tables,
    square_heights: Vec<[f32; 2]>,
    ground: Vec<Option<(u64, (f32, f32))>>,
    /// What this frame draws: the ranges of the top cap and of the rest, as a volume or not
    top: Vec<(u32, u32)>,
    rest: Vec<(u32, u32)>,
    volume: bool,
    /// Whether the last frame wanted each pixel's feature over the relief (the relief's depth asked for); its target
    /// while it is drawn before the frame (`PixelFeatures`: its features in colors of their own, or their ids read by
    /// an effect)
    wants_varied: bool,
    pixel_features: Option<PixelFeatures>,
}

impl FillLayer {
    /// Triangulates and uploads the polygons (Mercator 0-1) and the feature of each (index below `feature_count`); the
    /// prism waits for the first frame in relief
    ///
    /// # Errors
    ///
    /// When the features need a table past the GPU's largest texture
    pub fn new(engine: &Engine, polygons: &Polygons, feature: &[u32], feature_count: usize) -> Result<Self, String> {
        let (device, queue, shared) = (&engine.gpu.device, &engine.gpu.queue, &engine.shared);
        let pipelines = Pipelines::of(device, shared);
        let features = Features::new(device, queue, shared, feature_count, Layout::FILL)?;
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("fill layer"),
            size: size_of::<FillUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let tables = Tables::new(device, queue, 1, (&[], &[]))?;
        let group = pipelines.group(device, &uniforms, None, &tables);
        let mut layer = Self {
            features,
            pipelines,
            uniforms,
            group,
            vertices: buffer(device, wgpu::BufferUsages::VERTEX, &[]),
            indices: buffer(device, wgpu::BufferUsages::INDEX, &[]),
            all: 0,
            polygons: OwnedPolygons::default(),
            picks: Vec::new(),
            square: shapes::SQUARE,
            prism: false,
            grid: Grid::over(DVec2::ZERO, DVec2::ZERO, 1.0),
            top_start: vec![0, 0],
            rest_start: vec![0, 0],
            visible: Visible::default(),
            tables,
            square_heights: Vec::new(),
            ground: Vec::new(),
            top: Vec::new(),
            rest: Vec::new(),
            volume: false,
            wants_varied: false,
            pixel_features: None,
        };

        layer.set_geometry(device, queue, polygons, feature);

        Ok(layer)
    }

    /// Replaces the polygons; `feature`: the feature of each polygon
    pub fn set_geometry(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, polygons: &Polygons, feature: &[u32]) {
        let (min, max) = isard_core::view::anchor::bounds(polygons.points).unwrap_or((DVec2::ZERO, DVec2::ZERO));

        self.square = shapes::square_for(min, max);
        self.polygons = OwnedPolygons::new(polygons);
        self.picks = picks_of(polygons, feature);
        self.upload(device, queue);
    }

    /// Builds the mesh of the polygons (with the prism once the layer was drawn in relief) and uploads it
    fn upload(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        let square = self.square;
        let mut mesh: Mesh = shapes::triangulate_with(&self.polygons.as_polygons(), square, self.prism);
        let chunks = shapes::chunk(&mut mesh, square);

        // Polygon numbers to features
        for vertex in &mut mesh.vertices {
            vertex.feature = self.picks.get(vertex.feature as usize).map_or(u32::MAX, |p| p.feature);
        }
        // The prisms held to the ground under their square: each vertex its square's
        if self.prism {
            shapes::levels_by_square(&mut mesh, &chunks);
        }
        // The tables: the squares' heights, read again; in relief, the triangles of the pixels' features
        let (triangles, ranges) = if self.prism {
            triangle_tables(&mesh, &chunks.top, &chunks.grid)
        } else {
            (Vec::new(), Vec::new())
        };

        if let Ok(tables) = Tables::new(device, queue, chunks.grid.len(), (&triangles, &ranges)) {
            self.tables = tables;
            self.group = self.pipelines.group(device, &self.uniforms, None, &self.tables);
        }
        self.square_heights = vec![[0.0; 2]; chunks.grid.len()];
        self.ground = vec![None; chunks.grid.len()];

        self.grid = chunks.grid;
        self.top_start = chunks.top;
        self.rest_start = chunks.rest;
        self.visible.invalidate();
        self.vertices = buffer(device, wgpu::BufferUsages::VERTEX, bytemuck::cast_slice(&mesh.vertices));
        self.indices = buffer(device, wgpu::BufferUsages::INDEX, bytemuck::cast_slice(&mesh.indices));
        self.all = mesh.top as u32;
    }

    /// Draws the ranges of the index buffer (first index, end) with the pipeline set
    fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        for &(first, end) in self.top.iter().chain(&self.rest) {
            pass.draw_indexed(first..end, 0, 0..1);
        }
    }

    /// Binds its groups and buffers for a draw, `group` its own (1)
    fn bind(&self, pass: &mut wgpu::RenderPass<'_>, encode: &Encode, group: &wgpu::BindGroup) {
        pass.set_bind_group(0, encode.view_group, &[]);
        pass.set_bind_group(1, group, &[]);
        pass.set_bind_group(2, &self.features.group, &[]);
        pass.set_vertex_buffer(0, self.vertices.slice(..));
        pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
    }

    /// Holds the prisms of the squares in view to the ground under each (its lowest and highest, read again as the
    /// relief loads), as the vector tiles' are: their walls and caps cover far less of the screen than the body's
    /// whole range. Whether the table is in use
    fn hold_to_ground(&mut self, frame: &Frame, whole: (f64, f64), exaggeration: f32) -> bool {
        let Some((source, _)) = frame.relief else {
            return false;
        };
        let generation = source.generation();
        let whole = (whole.0 * f64::from(exaggeration), whole.1 * f64::from(exaggeration));
        let size = self.grid.size;
        let mut changed = false;

        for &square in self.visible.squares() {
            let s = square as usize;
            let ground = match self.ground.get(s).copied().flatten() {
                Some((read_at, ground)) if read_at == generation => ground,
                _ => {
                    let min = self.grid.min + self.grid.corner(square);
                    let ground = source.height_range(min, min + DVec2::splat(size));

                    if let Some(slot) = self.ground.get_mut(s) {
                        *slot = Some((generation, ground));
                    }

                    ground
                }
            };
            let (bottom, top) = prism_heights(ground, exaggeration, size, frame.view.body.radius, whole);
            let heights = [bottom as f32, top as f32];

            if let Some(slot) = self.square_heights.get_mut(s)
                && slot.map(f32::to_bits) != heights.map(f32::to_bits)
            {
                *slot = heights;
                changed = true;
            }
        }
        if changed {
            table::write(
                frame.queue,
                &self.tables.heights,
                bytemuck::cast_slice(&self.square_heights),
            );
        }

        true
    }

    /// Whether each pixel's feature is drawn this frame, over the relief, with the relief's depth there; its target at
    /// the canvas's size and its group bound to both. True while it waits for the relief's depth (a frame asked)
    fn prepare_varied(&mut self, frame: &Frame) -> bool {
        self.wants_varied = self.volume && (self.features.varied_colors() || frame.effect_ids);

        let Some(ground) = frame.ground_depth.filter(|_| self.wants_varied) else {
            if self.pixel_features.take().is_some() {
                self.group = self.pipelines.group(frame.device, &self.uniforms, None, &self.tables);
            }

            return self.wants_varied;
        };

        if self.pixel_features.as_ref().is_none_or(|t| t.size != frame.canvas) {
            self.pixel_features = Some(PixelFeatures::new(frame.device, frame.canvas));
        }

        let Some(target) = &mut self.pixel_features else {
            return false;
        };
        let pipelines = &self.pipelines;

        target.group = Some(pipelines.group(
            frame.device,
            &self.uniforms,
            Some((ground, &pipelines.no_features)),
            &self.tables,
        ));
        self.group = pipelines.group(
            frame.device,
            &self.uniforms,
            Some((ground, &target.color)),
            &self.tables,
        );

        false
    }
}

impl Layer for FillLayer {
    fn prepare(&mut self, frame: &Frame) -> bool {
        self.top.clear();
        self.rest.clear();
        if self.all == 0 || !self.features.layer.shows(frame.camera.zoom) {
            return false;
        }

        let view = frame.view;

        self.volume = frame.relief.is_some();
        if self.volume && !self.prism {
            self.prism = true;
            self.upload(frame.device, frame.queue);
        }

        // The squares in view (the prisms of a volume reach through `prism_range`, and their faces past the far plane
        // still count: kept on it); the fills are drawn where they are, on no other copy of the world
        let exaggeration = frame.relief.map_or(1.0, |(_, e)| e.max(1.0));
        let (bottom, top) = prism_range(&view.body);
        let heights = if self.volume {
            let scale = view.vertical * f64::from(exaggeration);

            (bottom * scale, top * scale)
        } else {
            (0.0, 0.0)
        };

        self.top.extend_from_slice(self.visible.update(
            &self.grid,
            &self.top_start,
            view,
            (heights, 0.0, 0.0, !self.volume),
        ));
        if self.top.is_empty() {
            return false;
        }
        // The bottom caps and the walls too, in relief
        if self.volume {
            pieces::ranges_into(self.visible.squares(), &self.rest_start, &mut self.rest);
        }

        let held = self.volume && self.prism && self.hold_to_ground(frame, (bottom, top), exaggeration);
        let ((xh, xl), (yh, yl)) = (
            isard_core::view::anchor::split(frame.camera.center.x),
            isard_core::view::anchor::split(frame.camera.center.y),
        );
        let ((gxh, gxl), (gyh, gyl)) = (
            isard_core::view::anchor::split(self.grid.min.x),
            isard_core::view::anchor::split(self.grid.min.y),
        );

        self.features.prepare(frame.queue, frame.camera.zoom, frame.pixel_ratio);
        frame.queue.write_buffer(
            &self.uniforms,
            0,
            bytemuck::bytes_of(&FillUniforms {
                center_hi: [xh, yh],
                center_lo: [xl, yl],
                heights: [
                    bottom as f32 * exaggeration,
                    top as f32 * exaggeration,
                    if self.volume { 1.0 } else { 0.0 },
                    if held { 1.0 } else { 0.0 },
                ],
                inverse: crate::render::matrix(&view.inverse),
                screen: [frame.canvas.0 as f32, frame.canvas.1 as f32, 0.0, 0.0],
                grid_min: [gxh, gyh, gxl, gyl],
                grid: [self.grid.size as f32, self.grid.cols as f32, self.grid.rows as f32, 0.0],
            }),
        );

        self.prepare_varied(frame)
    }

    fn wants_ground_depth(&self, zoom: f64) -> bool {
        self.wants_varied && self.features.layer.shows(zoom)
    }

    fn offscreen(&self, encoder: &mut wgpu::CommandEncoder, encode: &Encode, times: &mut PassTimes<'_, '_>) {
        let Some(target) = self.pixel_features.as_ref().filter(|_| !self.top.is_empty()) else {
            return;
        };
        // Not the layer's group: a pass takes in every group bound, and that one reads the target written here
        let Some(group) = &target.group else {
            return;
        };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("fills, pixel features"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &target.color,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            timestamp_writes: times.render(),
            ..Default::default()
        });

        pass.set_bind_group(0, encode.view_group, &[]);
        pass.set_bind_group(1, group, &[]);
        pass.set_bind_group(2, &self.features.group, &[]);
        pass.set_pipeline(&self.pipelines.feature);
        pass.draw(0..3, 0..1);
    }

    fn pick_ground(&self, m: DVec2, zoom: f64) -> Option<u32> {
        if !self.features.layer.shows(zoom) {
            return None;
        }

        // The last polygon drawn is on top
        let polygons = self.polygons.as_polygons();

        self.picks
            .iter()
            .rev()
            .find(|p| p.holds(&polygons, m))
            .map(|p| p.feature)
    }

    fn has_ids(&self) -> bool {
        true
    }

    /// Flat, or over the relief each pixel's feature (`prepare_varied`): a shadow volume from the clear stencil the picking pass
    /// starts with, left clear
    fn encode_ids(&self, pass: &mut wgpu::RenderPass<'_>, encode: &Encode) {
        if self.top.is_empty() || (self.volume && self.pixel_features.is_none()) {
            return;
        }

        self.bind(pass, encode, &self.group);
        if self.volume {
            pass.set_stencil_reference(0);
            pass.set_pipeline(&self.pipelines.ids_count);
            self.draw(pass);
            pass.set_pipeline(&self.pipelines.ids_varied);
        } else {
            pass.set_pipeline(&self.pipelines.ids);
        }
        self.draw(pass);
    }

    fn encode(&self, frame: &mut FramePass<'_>, encode: &Encode) {
        if self.top.is_empty() {
            return;
        }
        // A shadow volume counts from a clear stencil, and leaves it clear
        if self.volume {
            frame.clear_stencil();
        }

        let pass = frame.render();

        self.bind(pass, encode, &self.group);
        if self.volume {
            pass.set_stencil_reference(0);
            pass.set_pipeline(&self.pipelines.count);
            self.draw(pass);
            pass.set_pipeline(if self.pixel_features.is_some() {
                &self.pipelines.color_varied
            } else {
                &self.pipelines.color
            });
            self.draw(pass);
        } else {
            pass.set_pipeline(&self.pipelines.flat);
            self.draw(pass);
        }
    }
}

#[wasm_bindgen]
impl Engine {
    /// Fill layer of `feature_count` features: polygons given by their points (Mercator [0, 1], interleaved), the first
    /// point of each ring (`ring_start`, one more entry than rings), the first ring of each polygon (`polygon_start`,
    /// one more entry than polygons; the first ring is the outer one, the others holes) and the feature of each polygon
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when `feature_count` features need a table past the GPU's largest texture
    #[wasm_bindgen(js_name = addFills)]
    pub fn add_fills(
        &mut self,
        points: &[f64],
        ring_start: &[u32],
        polygon_start: &[u32],
        feature: &[u32],
        feature_count: usize,
    ) -> Result<u32, JsValue> {
        let points = isard_core::view::anchor::points(points);
        let polygons = Polygons {
            points: &points,
            ring_start,
            polygon_start,
        };
        let layer = FillLayer::new(self, &polygons, feature, feature_count).map_err(js)?;

        Ok(self.add_layer(Box::new(layer)))
    }

    /// New polygons for a fill layer (same arguments as `addFills`, the same features)
    #[wasm_bindgen(js_name = setFills)]
    pub fn set_fills(&mut self, id: u32, points: &[f64], ring_start: &[u32], polygon_start: &[u32], feature: &[u32]) {
        let points = isard_core::view::anchor::points(points);
        let (device, queue) = (self.gpu.device.clone(), self.gpu.queue.clone());

        if let Some(layer) = self.layer_mut::<FillLayer>(id) {
            let polygons = Polygons {
                points: &points,
                ring_start,
                polygon_start,
            };

            layer.set_geometry(&device, &queue, &polygons, feature);
        }
    }
}
