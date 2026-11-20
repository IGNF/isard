//! Network layer: edges between nodes, colored by a value per node (travel time, water depth…).
//!
//! The geometry is uploaded once: each edge, straight or along its line, is cut into pieces (`isard_core::mesh::pieces`), one
//! instance each, sorted by square of a grid over the network; each frame draws only the squares in view. Its lines
//! simplified to half a pixel at a few zooms (`isard_core::networks::levels`): zoomed out, the level of that zoom is
//! drawn, a fraction of the pieces. The nodes of each edge and its costs live in tables, the values of the nodes too:
//! a new set of values is a single upload of 4 bytes per node, and millions of pieces recolor at every mouse move.
//!
//! The value at a point of an edge is worked out per pixel: with costs, the quickest way there, min(t(A) + cost from
//! A, t(B) + cost from B), so an edge reached from both ends shows where the two fronts meet; without, the two values
//! interpolated. An unreached node (negative or 1e30 and above) reaches nothing. The halo (wide, faint, the reached
//! parts only) is a heat map laid under the lines (`heat`); in relief, where the hills hide it, or where half floats
//! cannot be drawn into, it is drawn directly, wide, before the lines.

mod bindings;
mod heat;

use crate::engine::Engine;
use crate::layer::{Encode, Frame, FramePass, Layer, PassTimes};
use crate::render::draw::groups::Described;
use crate::render::layers::features;
use crate::render::layers::features::lines::{buffer, grid_extent};
use crate::render::shaders::{self, Shader};
use crate::render::shared::overlay::{self, Overlay};
use crate::render::{Shared, shared::table};
use glam::DVec2;
use isard_core::draw::gpu::{Gpu, Table, TableFormat};
use isard_core::mesh::pieces::RELIEF_SEGMENTS;
use isard_core::mesh::pieces::{Grid, Lines, Piece, Visible};
use isard_core::networks::{self, NetworkStyle};
use isard_core::style::{RAMP_TEXELS, stops};
use std::rc::Rc;

/// The attributes of a piece: from and to, fractions, edge
const PIECE_ATTRIBUTES: [wgpu::VertexAttribute; 3] =
    wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x2, 2 => Uint32];
/// Bytes per piece
const STRIDE: u64 = size_of::<Piece>() as u64;
/// Bytes between the uniforms of the lines and the halo's (WebGPU's offset alignment)
const SLOT: u64 = 256;

/// The uniforms of a pass, as `network.wgsl` reads them
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct NetworkUniforms {
    draw: [f32; 4],
    style: [f32; 4],
    unreached: [f32; 4],
}

/// The pipelines of the network layers, made with the first: the lines, the halo drawn directly, the heat map's lines;
/// the heat map's blur and laying
pub struct Pipelines {
    /// Group 2: a pass's uniforms, the values, the edges' nodes, costs and scales, the ramp
    layout: wgpu::BindGroupLayout,
    lines: wgpu::RenderPipeline,
    /// The picking pass's lines
    pick: wgpu::RenderPipeline,
    halo: wgpu::RenderPipeline,
    heat_lines: wgpu::RenderPipeline,
    heat: heat::Pipelines,
}

impl Pipelines {
    fn new(device: &wgpu::Device, shared: &Shared) -> Self {
        let layout = group_layout(device);
        let module = shaders::module(device, &Shader::Network);
        let pipeline_layout = shared.pipeline_layout(device, "network", &[&shared.overlay_layout, &layout]);
        let pipeline = |fragment: &str, (format, samples), blend, depth_stencil| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(fragment),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vertex"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: STRIDE,
                        step_mode: wgpu::VertexStepMode::Instance,
                        attributes: &PIECE_ATTRIBUTES,
                    })],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(fragment),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(blend),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleStrip,
                    ..Default::default()
                },
                depth_stencil,
                multisample: crate::render::multisample(samples),
                multiview_mask: None,
                cache: None,
            })
        };
        // Hidden by the hills, in relief
        let occluded = Some(crate::render::occluded(wgpu::StencilState::default()));
        let add = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        };

        Self {
            lines: pipeline("fragment", shared.target(), crate::render::BLEND, occluded.clone()),
            pick: pipeline(
                "fragment_pick",
                (crate::render::PICK_FORMAT, 1),
                wgpu::BlendState::REPLACE,
                occluded.clone(),
            ),
            halo: pipeline("fragment_halo", shared.target(), crate::render::BLEND, occluded),
            // Off the frame, into the heat map
            heat_lines: pipeline(
                "fragment_heat",
                (heat::HEAT_FORMAT, 1),
                wgpu::BlendState { color: add, alpha: add },
                None,
            ),
            heat: heat::Pipelines::new(device, shared),
            layout,
        }
    }

    /// The pipelines of the engine's network layers, made with the first
    fn of(device: &wgpu::Device, shared: &Shared) -> Rc<Self> {
        shared
            .network
            .get_or_init(|| Rc::new(Self::new(device, shared)))
            .clone()
    }
}

/// A level of detail uploaded: its pieces, sorted by square, drawn up to `max_zoom`; its squares in view, kept from
/// frame to frame
#[cfg_attr(
    not(target_arch = "wasm32"),
    expect(dead_code, reason = "its count read by `networkStats`, in WebAssembly only")
)]
struct Level {
    pieces: wgpu::Buffer,
    count: usize,
    grid: Grid,
    start: Vec<u32>,
    max_zoom: f64,
    visible: Visible,
}

/// How the halo is drawn this frame
#[derive(Clone, Copy, PartialEq, Eq)]
enum Halo {
    None,
    /// Wide over the frame, before the lines
    Direct,
    /// As a heat map laid under the lines
    Heat,
}

/// A network layer: nodes and edges (their lines cut into pieces, at a few levels of detail), the node values that
/// color them
pub struct NetworkLayer {
    /// Current style, set by `setNetworkStyle`
    pub style: NetworkStyle,
    pipelines: Rc<Pipelines>,
    overlay: Overlay,
    /// Its overlay's group, made again as it prepares (the layer is drawn by wgpu alone until #529's step 8)
    overlay_group: wgpu::BindGroup,
    /// The uniforms of the lines' pass, then the halo's (`SLOT` apart), and their groups (2)
    uniforms: wgpu::Buffer,
    groups: [wgpu::BindGroup; 2],
    /// Node values (R32F, by handle: shared with the layers colored by them), costs of each edge (RG32F), width factor
    /// of each edge (R32F), colors of the values (`RAMP_TEXELS` RGBA)
    values: Rc<Table>,
    costs: wgpu::Texture,
    scales: wgpu::Texture,
    ramp: wgpu::Texture,
    with_costs: bool,
    /// Mercator origin of the piece positions, and the extent the relief is read over
    origin: DVec2,
    extent: (DVec2, DVec2),
    /// Finest first
    levels: Vec<Level>,
    nodes: usize,
    edge_count: usize,
    heat: heat::Heat,
    /// What this frame draws: the level, its ranges of pieces, its parts of a piece, its halo
    level: usize,
    ranges: Vec<(u32, u32)>,
    segments: u32,
    halo: Halo,
}

impl NetworkLayer {
    /// `mercator`: node positions in Mercator [0, 1] (y towards the south), interleaved; `edges`: node index pairs,
    /// interleaved; `lines`: the line of each edge from A to B (offsets of edge `e`'s points: `start[e] .. start[e +
    /// 1]`, points in Mercator, interleaved); `costs`: per edge, the cost of travelling it from A to B then from B to A
    ///
    /// # Errors
    ///
    /// When the edges are not node pairs or name a node past the last, or the nodes or edges need a table past the
    /// GPU's largest texture
    pub fn new(
        engine: &Engine,
        mercator: &[f64],
        edges: &[u32],
        lines: Option<(&[u32], &[f64])>,
        costs: Option<&[f32]>,
        style: NetworkStyle,
    ) -> Result<Self, String> {
        let (device, queue, shared) = (&engine.gpu.device, &engine.gpu.queue, &engine.shared);
        let nodes = mercator.len() / 2;

        networks::check_edges(edges, nodes)?;

        let edge_count = edges.len() / 2;
        // The points as they came, no copy (millions for a region): pairs of f64 are a DVec2
        let positions: &[DVec2] = bytemuck::cast_slice(&mercator[..nodes * 2]);
        let lines = lines.map(|(start, line)| Lines {
            start,
            points: bytemuck::cast_slice(&line[..line.len() / 2 * 2]),
        });
        let origin = isard_core::view::anchor::bounds(positions).map_or(DVec2::ZERO, |(min, max)| (min + max) / 2.0);
        let pipelines = Pipelines::of(device, shared);
        let table = |label, format, entries| table::texture(device, label, format, entries);
        let values = Rc::new(shared.memory.table(TableFormat::R32Float, nodes)?);
        let nodes_table = table("network edges", wgpu::TextureFormat::Rg32Uint, edge_count)?;
        let costs_table = table("network costs", wgpu::TextureFormat::Rg32Float, edge_count)?;
        let scales = table("network scales", wgpu::TextureFormat::R32Float, edge_count)?;
        let ramp = features::ramp_texture(device, "network ramp");
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("network"),
            size: 2 * SLOT,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        table::write(queue, &nodes_table, bytemuck::cast_slice(&edges[..edge_count * 2]));

        let view = |t: &wgpu::Texture| t.create_view(&wgpu::TextureViewDescriptor::default());
        let groups = groups(
            device,
            shared,
            &pipelines,
            &uniforms,
            [
                &shared.memory.objects().table(&values).clone(),
                &view(&nodes_table),
                &view(&costs_table),
                &view(&scales),
                &view(&ramp),
            ],
        );
        let levels: Vec<Level> = networks::levels(positions, edges, lines.as_ref(), origin)
            .into_iter()
            .map(|level| Level {
                pieces: buffer(
                    device,
                    wgpu::BufferUsages::VERTEX,
                    bytemuck::cast_slice(&level.pieces.pieces),
                ),
                count: level.pieces.pieces.len(),
                grid: level.pieces.grid,
                start: level.pieces.start,
                max_zoom: level.max_zoom,
                visible: Visible::default(),
            })
            .collect();
        let extent = grid_extent(&levels[0].grid);
        let overlay = Overlay::new(&shared.memory);
        let mut layer = Self {
            style,
            overlay_group: overlay.group(shared),
            overlay,
            uniforms,
            groups,
            values,
            costs: costs_table,
            scales,
            ramp,
            with_costs: false,
            origin,
            extent,
            levels,
            nodes,
            edge_count,
            heat: heat::Heat::new(device),
            level: 0,
            ranges: Vec::new(),
            segments: 1,
            halo: Halo::None,
            pipelines,
        };

        // Unreached until the first values
        layer.set_values(&shared.memory, &vec![-1.0; nodes]);
        layer.set_costs(queue, costs);
        layer.set_scales(queue, None);
        layer.set_ramp(queue, None);

        Ok(layer)
    }

    /// One value per node, in node order; negative (or 1e30 and above) = unreached
    pub fn set_values(&self, gpu: &dyn Gpu, values: &[f32]) {
        let n = values.len().min(self.nodes);

        gpu.write_table(&self.values, bytemuck::cast_slice(&values[..n]));
    }

    /// Per edge, the cost of travelling it from A to B then from B to A (Infinity: closed that way); None: values
    /// interpolated along the edges
    pub fn set_costs(&mut self, queue: &wgpu::Queue, costs: Option<&[f32]>) {
        self.with_costs = costs.is_some();
        if let Some(costs) = costs {
            table::write(
                queue,
                &self.costs,
                bytemuck::cast_slice(&networks::clamp_costs(costs, self.edge_count)),
            );
        }
    }

    /// Width factor of each edge (1 for all without)
    pub fn set_scales(&self, queue: &wgpu::Queue, scales: Option<&[f32]>) {
        table::write(
            queue,
            &self.scales,
            bytemuck::cast_slice(&networks::scales(scales, self.edge_count)),
        );
    }

    /// Colors of the values from 0 to the maximum: `RAMP_TEXELS` RGBA texels; None: the default ramp, green to red
    pub fn set_ramp(&self, queue: &wgpu::Queue, rgba: Option<&[u8]>) {
        let default = networks::default_ramp();
        let data = rgba.filter(|r| r.len() >= RAMP_TEXELS * 4).unwrap_or(&default);

        table::write(queue, &self.ramp, &data[..RAMP_TEXELS * 4]);
    }

    /// The node values (R32F, a table: node `i` at (i % 4096, i / 4096)), read by layers colored by them
    pub fn values(&self) -> &Rc<Table> {
        &self.values
    }

    /// Pieces in all (of the finest level), and drawn in the last frame
    #[cfg(target_arch = "wasm32")]
    pub fn counts(&self) -> (usize, u32) {
        (
            self.levels.first().map_or(0, |l| l.count),
            self.ranges.iter().map(|(first, end)| end - first).sum(),
        )
    }

    /// Writes the uniforms of a pass (`slot`: 0 the lines, 1 the halo): its width (device pixels), opacity, whether it
    /// is the halo, its parts of a piece
    fn write_pass(&self, queue: &wgpu::Queue, slot: u64, (width, opacity): (f64, f32), segments: u32) {
        let style = &self.style;

        queue.write_buffer(
            &self.uniforms,
            slot * SLOT,
            bytemuck::bytes_of(&NetworkUniforms {
                draw: [width as f32, opacity, slot as f32, segments as f32],
                style: [
                    style.max,
                    style.contour,
                    style.fade,
                    if self.with_costs { 1.0 } else { 0.0 },
                ],
                unreached: style.unreached,
            }),
        );
    }

    /// Draws this frame's pieces with the group of `slot`
    fn draw(&self, pass: &mut wgpu::RenderPass<'_>, view_group: &wgpu::BindGroup, slot: usize, segments: u32) {
        let pieces = &self.levels[self.level].pieces;

        pass.set_bind_group(0, view_group, &[]);
        pass.set_bind_group(1, &self.overlay_group, &[]);
        pass.set_bind_group(2, &self.groups[slot], &[]);
        // Each range from its own first piece (no first instance on WebGL2)
        for &(first, end) in &self.ranges {
            pass.set_vertex_buffer(0, pieces.slice(u64::from(first) * STRIDE..u64::from(end) * STRIDE));
            pass.draw(0..2 * (segments + 1), 0..end - first);
        }
    }
}

/// The layout of a network's group (2): a pass's uniforms, the values, the edges' nodes, costs and scales, the ramp
fn group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let texture = |binding, sample_type| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type,
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    };

    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("network"),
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
            table::layout_entry(1),
            texture(2, wgpu::TextureSampleType::Uint),
            table::layout_entry(3),
            table::layout_entry(4),
            texture(5, wgpu::TextureSampleType::Float { filterable: true }),
            wgpu::BindGroupLayoutEntry {
                binding: 6,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
        ],
    })
}

/// The groups (2) of the lines' pass and the halo's: their uniforms (`SLOT` apart), the tables, the ramp
fn groups(
    device: &wgpu::Device,
    shared: &Shared,
    pipelines: &Pipelines,
    uniforms: &wgpu::Buffer,
    views: [&wgpu::TextureView; 5],
) -> [wgpu::BindGroup; 2] {
    let group = |slot: u64| {
        let texture = |binding: u32| wgpu::BindGroupEntry {
            binding,
            resource: wgpu::BindingResource::TextureView(views[binding as usize - 1]),
        };

        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("network"),
            layout: &pipelines.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: uniforms,
                        offset: slot * SLOT,
                        size: wgpu::BufferSize::new(size_of::<NetworkUniforms>() as u64),
                    }),
                },
                texture(1),
                texture(2),
                texture(3),
                texture(4),
                texture(5),
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: wgpu::BindingResource::Sampler(&shared.linear),
                },
            ],
        })
    };

    [group(0), group(1)]
}

impl Layer for NetworkLayer {
    fn prepare(&mut self, frame: &Frame) -> bool {
        self.ranges.clear();
        if self.nodes == 0 || self.levels.is_empty() {
            return false;
        }

        let zoom = frame.camera.zoom;
        let exaggeration = frame.relief.map(|(_, e)| e);
        let look = overlay::look(self.origin, frame.view, exaggeration, 0.0);

        self.level = self.levels.iter().rposition(|l| l.max_zoom >= zoom).unwrap_or(0);

        let level = &mut self.levels[self.level];

        self.ranges
            .extend_from_slice(level.visible.update(&level.grid, &level.start, frame.view, look));
        if self.ranges.is_empty() {
            return false;
        }
        self.overlay.prepare(&frame.scene(), self.origin, self.extent);
        self.overlay_group = self.overlay.group(frame.shared);

        let ratio = frame.pixel_ratio;
        let relief = frame.relief.is_some();
        let segments = if relief { RELIEF_SEGMENTS } else { 1 };
        let halo_width = stops(&self.style.halo, zoom);

        self.segments = segments;
        self.write_pass(
            frame.queue,
            0,
            (stops(&self.style.width, zoom) * ratio, self.style.opacity),
            segments,
        );
        self.halo = if halo_width <= 0.0 || self.style.halo_opacity <= 0.0 {
            Halo::None
        } else if relief || !frame.shared.float_targets {
            self.write_pass(frame.queue, 1, (halo_width * ratio, self.style.halo_opacity), segments);

            Halo::Direct
        } else {
            let canvas = (
                (frame.camera.width * ratio).round() as u32,
                (frame.camera.height * ratio).round() as u32,
            );

            self.write_pass(frame.queue, 1, (heat::line_width(), 1.0), 1);
            self.heat.prepare(
                (frame.device, frame.queue, frame.shared),
                &self.pipelines.heat,
                canvas,
                (halo_width * ratio * 0.5 + 1.0, f64::from(self.style.halo_opacity)),
            );

            Halo::Heat
        };

        false
    }

    fn repeats(&self) -> bool {
        false
    }

    fn offscreen(&self, encoder: &mut wgpu::CommandEncoder, encode: &Encode, times: &mut PassTimes<'_, '_>) {
        if self.halo != Halo::Heat || self.ranges.is_empty() {
            return;
        }

        if let Some(mut pass) = self.heat.lines_pass(encoder, times) {
            pass.set_pipeline(&self.pipelines.heat_lines);
            self.draw(&mut pass, encode.view_group, 1, 1);
        }
        self.heat.blur(encoder, &self.pipelines.heat, times);
    }

    fn encode(&self, frame: &mut FramePass<'_>, encode: &Encode) {
        if self.ranges.is_empty() {
            return;
        }

        let pass = frame.render();

        match self.halo {
            Halo::None => {}
            Halo::Direct => {
                pass.set_pipeline(&self.pipelines.halo);
                self.draw(pass, encode.view_group, 1, self.segments);
            }
            Halo::Heat => self.heat.lay(pass, &self.pipelines.heat),
        }
        pass.set_pipeline(&self.pipelines.lines);
        self.draw(pass, encode.view_group, 0, self.segments);
    }

    fn pickable(&self) -> bool {
        !self.ranges.is_empty()
    }

    fn encode_pick(&self, pass: &mut wgpu::RenderPass<'_>, encode: &Encode) {
        if self.ranges.is_empty() {
            return;
        }

        pass.set_pipeline(&self.pipelines.pick);
        self.draw(pass, encode.view_group, 0, self.segments);
    }
}
