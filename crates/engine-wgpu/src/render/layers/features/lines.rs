//! Line layer: polylines styled per feature (color, or a value through the layer's ramp; width as zoom stops), with
//! round caps and joins, dashes and a layer opacity: rivers, outlines, routes, casings (a wider line under another).
//!
//! The geometry is that of the network layer (`isard_core::mesh::pieces`): each polyline is an edge whose line is its points,
//! cut into pieces sorted by square, so only the squares in view are drawn, and in relief the pieces stand on the ground
//! and the hills hide them. Each piece is a strip (`lines.wgsl`) built on screen, wide enough for its round caps: two
//! pieces meeting at a point overlap in a round join. A translucent layer draws through the stencil, so that the
//! overlaps of its joins are not blended twice.

use crate::engine::Engine;
use crate::gpu::js;
use crate::layer::{Encode, Frame, FramePass, Layer};
use crate::render::layers::features::{self, Features};
use crate::render::shared::overlay::{self, Overlay};
use crate::render::{Shared, shared::table, shared::view};
use glam::DVec2;
use isard_core::mesh::pieces::{Grid, Piece, Visible, ranges_into};
use isard_core::mesh::vector_tiles::{BUCKETS, line_layer};
use isard_core::style::Layout;
use std::rc::Rc;
use wasm_bindgen::prelude::*;

/// Parts of each piece in relief: a straight piece would cut through the bumps of the ground between its ends
pub const RELIEF_SEGMENTS: u32 = 8;
/// Vertices a bucket of pieces sorted by their parts is drawn past per part it allows (`parts`, `lines.wgsl`'s
/// `PARTS_STRIDE`)
pub const PARTS_STRIDE: u32 = 32;
/// Caps of a line's ends (`lines.wgsl`): round
const CAP_ROUND: f32 = 1.0;

/// The attributes of a piece: from and to, fractions, line
const PIECE_ATTRIBUTES: [wgpu::VertexAttribute; 3] =
    wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x2, 2 => Uint32];
/// The heights of a piece's ends, lines in space
const HEIGHT_ATTRIBUTES: [wgpu::VertexAttribute; 1] = wgpu::vertex_attr_array![3 => Float32x2];
/// Bytes per piece
const STRIDE: u64 = size_of::<Piece>() as u64;
/// Bytes per piece's heights: two f32, one per end
const HEIGHT_STRIDE: u64 = 8;
/// Frames the relief's generation lasts before the pieces are sorted again for it
#[cfg(not(feature = "webgl"))]
const SETTLED_FRAMES: u32 = 10;
/// The pieces' buffer: read back to be sorted by their parts over the relief (`parts`), written again sorted
const PIECES_USAGE: wgpu::BufferUsages = wgpu::BufferUsages::VERTEX
    .union(wgpu::BufferUsages::COPY_SRC)
    .union(wgpu::BufferUsages::COPY_DST);
/// The line shaders, after the declarations of `line` and `line_table` (`DECLARATIONS`): also the vector tiles' lines
pub const WGSL: &str = include_str!("lines.wgsl");
/// A line layer's declarations: its uniforms (dashes, then the parts of a piece, the caps, the extra width, whether
/// the heights are above the sea) and the table of its lines (feature and length of each)
const DECLARATIONS: &str = "
struct Line {
  dash: vec4<f32>,
  params: vec4<f32>,
}

@group(3) @binding(0) var<uniform> line: Line;
@group(3) @binding(1) var line_table: texture_2d<f32>;
";
const _: () = assert!(STRIDE == 28);

/// Geometry of a line layer: polylines in Mercator, each with its feature
pub use isard_core::mesh::vector_tiles::Polylines;

/// The layer's own uniforms, as `lines.wgsl` reads them
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct LineUniforms {
    dash: [f32; 4],
    params: [f32; 4],
}

/// The stencil of a layer drawing each pixel once (a translucent line's joins overlap): marked with the layer's
/// reference (`FramePass::stencil_reference`), drawn where it is not yet
pub fn once() -> wgpu::StencilState {
    let face = wgpu::StencilFaceState {
        compare: wgpu::CompareFunction::NotEqual,
        fail_op: wgpu::StencilOperation::Keep,
        depth_fail_op: wgpu::StencilOperation::Keep,
        pass_op: wgpu::StencilOperation::Replace,
    };

    wgpu::StencilState {
        front: face,
        back: face,
        read_mask: 0xff,
        write_mask: 0xff,
    }
}

/// The pipelines of the line layers, made with the first: on the ground or in space, opaque or through the stencil
pub struct Pipelines {
    /// Group 3: the layer's uniforms and its line table
    layout: wgpu::BindGroupLayout,
    /// [on the ground, in space] × [opaque, translucent]
    render: [[wgpu::RenderPipeline; 2]; 2],
    /// The picking pass's, [on the ground, in space]
    pick: [wgpu::RenderPipeline; 2],
    /// The parts of the pieces over the relief, to sort them by (`parts`)
    #[cfg(not(feature = "webgl"))]
    parts: super::parts::PartsPipeline,
}

impl Pipelines {
    fn new(device: &wgpu::Device, shared: &Shared) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("lines"),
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
            ],
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("lines"),
            source: wgpu::ShaderSource::Wgsl(
                format!(
                    "{}\n{}\n{}\n{DECLARATIONS}{WGSL}",
                    view::WGSL,
                    overlay::wgsl(),
                    features::wgsl(Layout::LINE),
                )
                .into(),
            ),
        });
        let pipeline_layout = shared.pipeline_layout(
            device,
            "lines",
            &[&shared.overlay_layout, &shared.features_layout, &layout],
        );
        // `pick`: into the picking pass (its target, no blending), else the frame
        let pipeline = |lifted: bool, translucent: bool, pick: bool| {
            let pieces = wgpu::VertexBufferLayout {
                array_stride: STRIDE,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &PIECE_ATTRIBUTES,
            };
            let heights = wgpu::VertexBufferLayout {
                array_stride: HEIGHT_STRIDE,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &HEIGHT_ATTRIBUTES,
            };
            let buffers = [Some(pieces), Some(heights)];
            // Translucent: each pixel blended once (the joins overlap)
            let stencil = if translucent {
                once()
            } else {
                wgpu::StencilState::default()
            };

            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("lines"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some(if lifted { "vertex_lifted" } else { "vertex" }),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    buffers: &buffers[..if lifted { 2 } else { 1 }],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(if pick { "fragment_pick" } else { "fragment" }),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    targets: &[Some(shared.color_target(pick))],
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleStrip,
                    ..Default::default()
                },
                // Hidden by the hills, in relief
                depth_stencil: Some(crate::render::occluded(stencil)),
                multisample: shared.multisample(pick),
                multiview_mask: None,
                cache: None,
            })
        };

        Self {
            render: [
                [pipeline(false, false, false), pipeline(false, true, false)],
                [pipeline(true, false, false), pipeline(true, true, false)],
            ],
            pick: [pipeline(false, false, true), pipeline(true, false, true)],
            #[cfg(not(feature = "webgl"))]
            parts: super::parts::PartsPipeline::new(
                device,
                &module,
                &[Some(wgpu::VertexBufferLayout {
                    array_stride: STRIDE,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &PIECE_ATTRIBUTES,
                })],
                &shared.overlay_layout,
            ),
            layout,
        }
    }

    /// The pipelines of the engine's line layers, made with the first
    fn of(device: &wgpu::Device, shared: &Shared) -> Rc<Self> {
        shared.lines.get_or_init(|| Rc::new(Self::new(device, shared))).clone()
    }
}

/// A line layer: its polylines cut into pieces sorted by grid square, one instanced strip each, and the table of their
/// lines (feature, length) that the dashes and styles read
pub struct LineLayer {
    /// Per-feature style (color, width stops, values) and visibility
    pub features: Features,
    /// Dash and gap lengths, in line widths, then a second pair (0, 0 without); 0: solid
    pub dash: [f32; 4],
    /// Their heights are above the sea, else above the ground
    pub sea: bool,
    pipelines: Rc<Pipelines>,
    overlay: Overlay,
    uniforms: wgpu::Buffer,
    /// Group 3: the uniforms and the line table
    group: wgpu::BindGroup,
    pieces: wgpu::Buffer,
    /// The heights of the pieces' ends, when the lines are in space
    heights: Option<wgpu::Buffer>,
    /// Its pieces sorted by their parts over the relief (`parts`), through WebGPU: the relief's generation they were
    /// sorted at, and per bucket the first of each square (and the end); their ranges in view, per bucket
    sorted: Option<(u64, [Vec<u32>; 4])>,
    bucket_ranges: [Vec<(u32, u32)>; 4],
    /// Tells its pieces from the next ones (`set_geometry`): a reading under way for them
    serial: u64,
    #[cfg(not(feature = "webgl"))]
    sorting: Option<super::parts::PartsReading>,
    /// The relief's last generation and the frames it has lasted, to sort its pieces once it settles
    #[cfg(not(feature = "webgl"))]
    settling: (u64, u32),
    origin: DVec2,
    grid: Grid,
    start: Vec<u32>,
    count: usize,
    /// The squares in view and their pieces, kept from frame to frame
    visible: Visible,
    /// What this frame draws: the ranges of pieces, in relief or not, through the stencil or not
    ranges: Vec<(u32, u32)>,
    relief: bool,
    translucent: bool,
}

impl LineLayer {
    /// Cuts the polylines (Mercator 0-1) into pieces and uploads them with the line table; `feature_count` features.
    /// `heights` (metres, one per point; empty: on the ground) put them in space, above the sea if `sea`
    ///
    /// # Errors
    ///
    /// When the features or the lines need a table past the GPU's largest texture
    pub fn new(
        engine: &Engine,
        geometry: &Polylines,
        (heights, sea): (&[f64], bool),
        feature_count: usize,
    ) -> Result<Self, String> {
        let (device, queue, shared) = (&engine.gpu.device, &engine.gpu.queue, &engine.shared);
        let pipelines = Pipelines::of(device, shared);
        let features = Features::new(device, queue, shared, feature_count, Layout::LINE)?;
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("line layer"),
            size: size_of::<LineUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let (built, lines, origin, lifted) = line_layer(geometry, heights);
        let table = table::filled(
            device,
            queue,
            "lines",
            wgpu::TextureFormat::Rg32Float,
            bytemuck::cast_slice(&lines),
        )?;

        Ok(Self {
            features,
            dash: [0.0; 4],
            sea,
            group: group(device, &pipelines, &uniforms, &table),
            pipelines,
            overlay: Overlay::new(device, shared),
            uniforms,
            pieces: buffer(device, PIECES_USAGE, bytemuck::cast_slice(&built.pieces)),
            heights: lifted.map(|h| buffer(device, wgpu::BufferUsages::VERTEX, bytemuck::cast_slice(&h))),
            sorted: None,
            bucket_ranges: Default::default(),
            serial: 0,
            #[cfg(not(feature = "webgl"))]
            sorting: None,
            #[cfg(not(feature = "webgl"))]
            settling: (0, 0),
            origin,
            count: built.pieces.len(),
            grid: built.grid,
            start: built.start,
            visible: Visible::default(),
            ranges: Vec::new(),
            relief: false,
            translucent: false,
        })
    }

    /// Replaces the lines (the styles stay, by feature); `heights` as `new` takes them
    ///
    /// # Errors
    ///
    /// When the lines need a table past the GPU's largest texture: the layer then keeps its lines
    pub fn set_geometry(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        geometry: &Polylines,
        heights: &[f64],
    ) -> Result<(), String> {
        let (built, lines, origin, lifted) = line_layer(geometry, heights);
        // The new table first: if it cannot be made, the layer keeps its lines
        let table = table::filled(
            device,
            queue,
            "lines",
            wgpu::TextureFormat::Rg32Float,
            bytemuck::cast_slice(&lines),
        )?;

        self.group = group(device, &self.pipelines, &self.uniforms, &table);
        self.pieces = buffer(device, PIECES_USAGE, bytemuck::cast_slice(&built.pieces));
        // Sorted again once their parts are read
        self.sorted = None;
        self.serial += 1;
        self.heights = lifted.map(|h| buffer(device, wgpu::BufferUsages::VERTEX, bytemuck::cast_slice(&h)));
        self.origin = origin;
        self.count = built.pieces.len();
        self.grid = built.grid;
        self.start = built.start;
        self.visible.invalidate();
        // The extent changed: a new page table
        self.overlay.invalidate();

        Ok(())
    }
}

/// Mercator bounds of the grid pieces are sorted by: the extent the relief is read over
pub(crate) fn grid_extent(grid: &Grid) -> (DVec2, DVec2) {
    let size = DVec2::new(f64::from(grid.cols), f64::from(grid.rows)) * grid.size;

    (grid.min, grid.min + size)
}

/// The group (3) of a line layer: its uniforms and its line table
fn group(
    device: &wgpu::Device,
    pipelines: &Pipelines,
    uniforms: &wgpu::Buffer,
    table: &wgpu::Texture,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("lines"),
        layout: &pipelines.layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: uniforms.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(
                    &table.create_view(&wgpu::TextureViewDescriptor::default()),
                ),
            },
        ],
    })
}

/// A buffer of `usage` holding `bytes` (at least 4: a buffer is never empty). One usage each: WebGL2 binds a buffer
/// as vertices or as indices, never both
pub(crate) fn buffer(device: &wgpu::Device, usage: wgpu::BufferUsages, bytes: &[u8]) -> wgpu::Buffer {
    use wgpu::util::DeviceExt as _;

    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("features"),
        contents: if bytes.len() < 4 { &[0; 4] } else { bytes },
        usage,
    })
}

impl Layer for LineLayer {
    fn prepare(&mut self, frame: &Frame) -> bool {
        self.ranges.clear();
        if self.count == 0 || !self.features.layer.shows(frame.camera.zoom) {
            return false;
        }

        let exaggeration = frame.relief.map(|(_, e)| e);
        let look = overlay::look(self.origin, frame.view, exaggeration, 0.0);

        self.ranges
            .extend_from_slice(self.visible.update(&self.grid, &self.start, frame.view, look));
        if self.ranges.is_empty() {
            return false;
        }
        self.relief = frame.relief.is_some();
        // A translucent color too (a feature's, or the ramp's): the joins would show as darker dots
        self.translucent = self.features.translucent();
        self.overlay.prepare(frame, self.origin, grid_extent(&self.grid));
        // Through WebGPU, its pieces over the relief sorted by their parts (the relief read from the overlay just prepared)
        #[cfg(not(feature = "webgl"))]
        let sorting = self.sort_pieces(frame);
        #[cfg(feature = "webgl")]
        let sorting = false;

        if let Some((_, starts)) = &self.sorted {
            for (ranges, starts) in self.bucket_ranges.iter_mut().zip(starts) {
                ranges_into(self.visible.squares(), starts, ranges);
            }
        }
        self.features.prepare(frame.queue, frame.camera.zoom, frame.pixel_ratio);

        let segments = if self.relief { RELIEF_SEGMENTS } else { 1 };

        frame.queue.write_buffer(
            &self.uniforms,
            0,
            bytemuck::bytes_of(&LineUniforms {
                dash: self.dash,
                params: [segments as f32, CAP_ROUND, 0.0, if self.sea { 1.0 } else { 0.0 }],
            }),
        );

        sorting
    }

    fn encode(&self, frame: &mut FramePass<'_>, encode: &Encode) {
        if self.ranges.is_empty() {
            return;
        }

        let lifted = self.heights.is_some();
        // Translucent: a stencil reference of its own, each pixel drawn once
        let reference = if self.translucent { frame.stencil_reference() } else { 0 };
        let pass = frame.render();

        pass.set_pipeline(&self.pipelines.render[usize::from(lifted)][usize::from(self.translucent)]);
        pass.set_stencil_reference(reference);
        self.record(pass, encode);
    }

    fn pickable(&self) -> bool {
        !self.ranges.is_empty()
    }

    fn encode_pick(&self, pass: &mut wgpu::RenderPass<'_>, encode: &Encode) {
        if self.ranges.is_empty() {
            return;
        }

        pass.set_pipeline(&self.pipelines.pick[usize::from(self.heights.is_some())]);
        self.record(pass, encode);
    }
}

impl LineLayer {
    /// Over the relief, its pieces on the ground sorted by their parts (`parts`): the reading under way taken in once
    /// read back, else one started once the relief settled since they were sorted; whether they wait to be
    #[cfg(not(feature = "webgl"))]
    fn sort_pieces(&mut self, frame: &Frame) -> bool {
        use super::parts::{PartsReading, Read};
        use isard_core::mesh::pieces::{Laid, by_parts};

        let Some((source, _)) = frame.relief.filter(|_| self.heights.is_none() && self.count > 0) else {
            self.sorting = None;

            return false;
        };
        let generation = source.generation();

        if let Some(reading) = &self.sorting {
            // From where they lie: square after square, or by bucket already
            let laid = match &self.sorted {
                Some((_, starts)) => Laid::ByBucket(starts),
                None => Laid::BySquare(&self.start),
            };

            match reading.read(|parts, pieces: &[Piece]| by_parts(pieces, parts, laid)) {
                Read::Waiting => return true,
                Read::Done((pieces, starts)) if reading.of().0 == self.serial => {
                    // In their own buffer, as many
                    frame.queue.write_buffer(&self.pieces, 0, bytemuck::cast_slice(&pieces));
                    self.sorted = Some((reading.of().1, starts));
                }
                Read::Failed | Read::Done(_) => {}
            }
            self.sorting = None;
        }

        // Sorted again once the relief under them settles: not at each of its generations as it comes (sorting a
        // million pieces takes some 15 ms), drawn meanwhile as last sorted
        if self.settling.0 == generation {
            self.settling.1 += 1;
        } else {
            self.settling = (generation, 0);
        }

        let stale = self.sorted.as_ref().is_none_or(|(at, _)| *at != generation);

        if stale && (self.sorted.is_none() || self.settling.1 >= SETTLED_FRAMES) {
            self.sorting = PartsReading::start(
                (frame.device, frame.queue),
                &self.pipelines.parts,
                (&self.pieces, STRIDE, self.overlay.group()),
                (self.serial, generation),
            );
        }

        stale
    }

    /// Records the draws of its pieces in view, the pipeline set
    fn record(&self, pass: &mut wgpu::RenderPass<'_>, encode: &Encode) {
        let segments = if self.relief { RELIEF_SEGMENTS } else { 1 };

        pass.set_bind_group(0, encode.view_group, &[]);
        pass.set_bind_group(1, self.overlay.group(), &[]);
        pass.set_bind_group(2, &self.features.group, &[]);
        pass.set_bind_group(3, &self.group, &[]);
        // Over the relief, sorted by their parts: each bucket with the vertices of its parts, told by the first vertex
        if self.sorted.is_some() && self.relief && self.heights.is_none() {
            for (&parts, ranges) in BUCKETS.iter().zip(&self.bucket_ranges) {
                for &(first, end) in ranges {
                    pass.set_vertex_buffer(0, self.pieces.slice(u64::from(first) * STRIDE..u64::from(end) * STRIDE));
                    pass.draw(
                        parts * PARTS_STRIDE..parts * PARTS_STRIDE + 2 * (parts + 1),
                        0..end - first,
                    );
                }
            }

            return;
        }
        // Each range from its own first piece (no first instance on WebGL2)
        for &(first, end) in &self.ranges {
            pass.set_vertex_buffer(0, self.pieces.slice(u64::from(first) * STRIDE..u64::from(end) * STRIDE));
            if let Some(heights) = &self.heights {
                pass.set_vertex_buffer(
                    1,
                    heights.slice(u64::from(first) * HEIGHT_STRIDE..u64::from(end) * HEIGHT_STRIDE),
                );
            }
            pass.draw(0..2 * (segments + 1), 0..end - first);
        }
    }
}

#[wasm_bindgen]
impl Engine {
    /// Line layer of `feature_count` features: polylines given by their points (Mercator [0, 1], interleaved), the
    /// first point of each (`start`, one more entry than lines) and the feature each one belongs to
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when the features or the lines need a table past the GPU's largest texture
    // `heights`: metres, one per point, the lines in space (above the ground, or the sea if `sea`); none: draped
    #[wasm_bindgen(js_name = addLines)]
    pub fn add_lines(
        &mut self,
        points: &[f64],
        start: &[u32],
        feature: &[u32],
        feature_count: usize,
        heights: Option<Vec<f64>>,
        sea: Option<bool>,
    ) -> Result<u32, JsValue> {
        let geometry = Polylines { points, start, feature };
        let heights = heights.unwrap_or_default();
        let layer = LineLayer::new(self, &geometry, (&heights, sea.unwrap_or(false)), feature_count).map_err(js)?;

        Ok(self.add_layer(Box::new(layer)))
    }

    /// New lines for a line layer (same arguments as `addLines`, the same features)
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when the lines need a table past the GPU's largest texture; the layer then keeps its
    /// lines
    #[wasm_bindgen(js_name = setLines)]
    pub fn set_lines(
        &mut self,
        id: u32,
        points: &[f64],
        start: &[u32],
        feature: &[u32],
        heights: Option<Vec<f64>>,
        sea: Option<bool>,
    ) -> Result<(), JsValue> {
        let (device, queue) = (self.gpu.device.clone(), self.gpu.queue.clone());

        if let Some(layer) = self.layer_mut::<LineLayer>(id) {
            layer.sea = sea.unwrap_or(false);
            layer
                .set_geometry(
                    &device,
                    &queue,
                    &Polylines { points, start, feature },
                    &heights.unwrap_or_default(),
                )
                .map_err(js)?;
        }

        Ok(())
    }

    /// Dashes of a line layer, in line widths (`MapLibre`'s `line-dasharray`); 0, 0: solid
    #[wasm_bindgen(js_name = setLineDash)]
    pub fn set_line_dash(&mut self, id: u32, dash: f32, gap: f32) {
        if let Some(layer) = self.layer_mut::<LineLayer>(id) {
            layer.dash = [dash.max(0.0), gap.max(0.0), 0.0, 0.0];
        }
    }
}
