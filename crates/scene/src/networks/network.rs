//! A network layer without a GPU: edges between nodes, colored by a value per node (travel time, water depth…).
//!
//! The geometry is put in the GPU's memory once: each edge, straight or along its line, is cut into pieces
//! (`isard_core::mesh::pieces`), one instance each, sorted by square of a grid over the network; each frame draws only
//! the squares in view. Its lines simplified to half a pixel at a few zooms (`isard_core::networks::levels`): zoomed
//! out, the level of that zoom is drawn, a fraction of the pieces. The nodes of each edge and its costs live in tables,
//! the values of the nodes too: a new set of values is a single upload of 4 bytes per node, and millions of pieces
//! recolor at every mouse move.
//!
//! The value at a point of an edge is worked out per pixel: with costs, the quickest way there, min(t(A) + cost from
//! A, t(B) + cost from B), so an edge reached from both ends shows where the two fronts meet; without, the two values
//! interpolated. An unreached node (negative or 1e30 and above) reaches nothing. The halo (wide, faint, the reached
//! parts only) is drawn directly, wide, before the lines (`Material::Network { halo }`), or by the backend as a heat
//! map laid under them when it can (`prepare`'s `heat`: flat ground, targets of half floats), with the halo's slot of
//! uniforms and the pieces in view (`heat_draws`).

use crate::frame::Frame;
use crate::overlay::{self, Overlay};
use glam::DVec2;
use isard_core::draw::gpu::{Buffer, BufferUse, Gpu, Table, TableFormat};
use isard_core::draw::{Bindings, Draw, DrawList, Group, Handle, Material, Mesh, Passes, Resources, Span};
use isard_core::mesh::pieces::{Grid, Lines, Piece, RELIEF_SEGMENTS, Visible};
use isard_core::networks::{self, NetworkStyle};
use isard_core::style::{RAMP_TEXELS, stops};
use std::rc::Rc;

const _: () = assert!(size_of::<Piece>() == 28);

/// Bytes between the uniforms of the lines and the halo's (WebGPU's offset alignment)
pub const SLOT: u32 = isard_core::draw::gpu::UNIFORM_SLOT;

/// The uniforms of a pass, as `network.wgsl` reads them
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct NetworkUniforms {
    draw: [f32; 4],
    style: [f32; 4],
    unreached: [f32; 4],
}

/// A level of detail: its pieces, sorted by square, drawn up to `max_zoom`; its squares in view, kept from frame to
/// frame
struct Level {
    pieces: Buffer,
    count: usize,
    grid: Grid,
    start: Vec<u32>,
    max_zoom: f64,
    visible: Visible,
}

/// How the halo is drawn this frame
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Halo {
    /// Not at all
    None,
    /// Wide over the frame, before the lines
    Direct,
    /// As a heat map the backend lays under the lines
    Heat,
}

/// A network layer: nodes and edges (their lines cut into pieces, at a few levels of detail), the node values that
/// color them
pub struct NetworkLayer {
    /// Current style, set by `setNetworkStyle`
    pub style: NetworkStyle,
    overlay: Overlay,
    /// The uniforms of the lines' pass, then the halo's (`SLOT` apart)
    uniforms: Buffer,
    /// Node values (R32F, shared with the layers colored by them), the nodes of each edge (RG32UI), its costs (RG32F),
    /// its width factor (R32F), the colors of the values (`RAMP_TEXELS` RGBA)
    values: Rc<Table>,
    edges: Table,
    costs: Table,
    scales: Table,
    ramp: Table,
    with_costs: bool,
    /// Mercator origin of the piece positions, and the extent the relief is read over
    origin: DVec2,
    extent: (DVec2, DVec2),
    /// Finest first
    levels: Vec<Level>,
    nodes: usize,
    edge_count: usize,
    /// What this frame draws: the level, its ranges of pieces, its parts of a piece, its halo
    level: usize,
    ranges: Vec<(u32, u32)>,
    segments: u32,
    halo: Halo,
    list: DrawList,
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
        gpu: &dyn Gpu,
        mercator: &[f64],
        edges: &[u32],
        lines: Option<(&[u32], &[f64])>,
        costs: Option<&[f32]>,
        style: NetworkStyle,
    ) -> Result<Self, String> {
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
        let edge_table = gpu.table(TableFormat::Rg32Uint, edge_count)?;

        gpu.write_table(&edge_table, bytemuck::cast_slice(&edges[..edge_count * 2]));

        let levels: Vec<Level> = networks::levels(positions, edges, lines.as_ref(), origin)
            .into_iter()
            .map(|level| Level {
                pieces: gpu.buffer(BufferUse::Vertices, bytemuck::cast_slice(&level.pieces.pieces)),
                count: level.pieces.pieces.len(),
                grid: level.pieces.grid,
                start: level.pieces.start,
                max_zoom: level.max_zoom,
                visible: Visible::default(),
            })
            .collect();
        let extent = levels.first().map_or((DVec2::ZERO, DVec2::ZERO), |level| {
            let grid = &level.grid;

            (
                grid.min,
                grid.min + DVec2::new(f64::from(grid.cols), f64::from(grid.rows)) * grid.size,
            )
        });
        let mut layer = Self {
            style,
            overlay: Overlay::new(gpu),
            uniforms: gpu.uniforms(2 * u64::from(SLOT)),
            values: Rc::new(gpu.table(TableFormat::R32Float, nodes)?),
            edges: edge_table,
            costs: gpu.table(TableFormat::Rg32Float, edge_count)?,
            scales: gpu.table(TableFormat::R32Float, edge_count)?,
            ramp: gpu.table(TableFormat::Rgba8, RAMP_TEXELS)?,
            with_costs: false,
            origin,
            extent,
            levels,
            nodes,
            edge_count,
            level: 0,
            ranges: Vec::new(),
            segments: 1,
            halo: Halo::None,
            list: DrawList::default(),
        };

        // Unreached until the first values
        layer.set_values(gpu, &vec![-1.0; nodes]);
        layer.set_costs(gpu, costs);
        layer.set_scales(gpu, None);
        layer.set_ramp(gpu, None);

        Ok(layer)
    }

    /// One value per node, in node order; negative (or 1e30 and above) = unreached
    pub fn set_values(&self, gpu: &dyn Gpu, values: &[f32]) {
        let n = values.len().min(self.nodes);

        gpu.write_table(&self.values, bytemuck::cast_slice(&values[..n]));
    }

    /// Per edge, the cost of travelling it from A to B then from B to A (Infinity: closed that way); None: values
    /// interpolated along the edges
    pub fn set_costs(&mut self, gpu: &dyn Gpu, costs: Option<&[f32]>) {
        self.with_costs = costs.is_some();
        if let Some(costs) = costs {
            gpu.write_table(
                &self.costs,
                bytemuck::cast_slice(&networks::clamp_costs(costs, self.edge_count)),
            );
        }
    }

    /// Width factor of each edge (1 for all without)
    pub fn set_scales(&self, gpu: &dyn Gpu, scales: Option<&[f32]>) {
        gpu.write_table(
            &self.scales,
            bytemuck::cast_slice(&networks::scales(scales, self.edge_count)),
        );
    }

    /// Colors of the values from 0 to the maximum: `RAMP_TEXELS` RGBA texels; None: the default ramp, green to red
    pub fn set_ramp(&self, gpu: &dyn Gpu, rgba: Option<&[u8]>) {
        let default = networks::default_ramp();
        let data = rgba.filter(|r| r.len() >= RAMP_TEXELS * 4).unwrap_or(&default);

        gpu.write_table(&self.ramp, &data[..RAMP_TEXELS * 4]);
    }

    /// The node values (R32F, a table), read by layers colored by them
    #[must_use]
    pub fn values(&self) -> &Rc<Table> {
        &self.values
    }

    /// Pieces in all (of the finest level), and drawn in the last frame
    #[must_use]
    pub fn counts(&self) -> (usize, u32) {
        (
            self.levels.first().map_or(0, |l| l.count),
            self.ranges.iter().map(|(first, end)| end - first).sum(),
        )
    }

    /// Writes the uniforms of a pass (`slot`: 0 the lines, 1 the halo): its width (device pixels), opacity, whether it
    /// is the halo, its parts of a piece
    fn write_pass(&self, gpu: &dyn Gpu, slot: u32, (width, opacity): (f64, f32), segments: u32) {
        let style = &self.style;

        gpu.write(
            &self.uniforms,
            u64::from(slot * SLOT),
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

    /// Lists this frame's draws (its halo drawn directly, then its lines: its pieces in view at the level of the zoom)
    /// and writes what they read; `heat`, the width (device pixels) of the heat map's lines when the backend draws the
    /// halo as a heat map on flat ground (`Halo::Heat`, its lines from `heat_draws`), none where it cannot
    pub fn prepare(&mut self, frame: &Frame, heat: Option<f64>) {
        self.ranges.clear();
        self.list.clear(Passes::NONE);
        self.halo = Halo::None;
        if self.nodes == 0 || self.levels.is_empty() {
            return;
        }

        let zoom = frame.camera.zoom;
        let look = overlay::look(self.origin, frame.view, frame.relief.map(|(_, e)| e), 0.0);

        self.level = self.levels.iter().rposition(|l| l.max_zoom >= zoom).unwrap_or(0);

        let level = &mut self.levels[self.level];

        self.ranges
            .extend_from_slice(level.visible.update(&level.grid, &level.start, frame.view, look));
        if self.ranges.is_empty() {
            return;
        }
        self.overlay.prepare(frame, self.origin, self.extent);

        let ratio = frame.pixel_ratio;
        let relief = frame.relief.is_some();
        let segments = if relief { RELIEF_SEGMENTS } else { 1 };
        let halo_width = stops(&self.style.halo, zoom);

        self.segments = segments;
        self.write_pass(
            frame.gpu,
            0,
            (stops(&self.style.width, zoom) * ratio, self.style.opacity),
            segments,
        );
        self.halo = match heat.filter(|_| !relief) {
            _ if halo_width <= 0.0 || self.style.halo_opacity <= 0.0 => Halo::None,
            Some(line_width) => {
                self.write_pass(frame.gpu, 1, (line_width, 1.0), 1);

                Halo::Heat
            }
            None => {
                self.write_pass(frame.gpu, 1, (halo_width * ratio, self.style.halo_opacity), segments);

                Halo::Direct
            }
        };

        let lines = Material::Network { halo: false };
        let spans = |segments: u32| {
            self.ranges
                .iter()
                .map(move |&range| Span::instances(range, (0, 2 * (segments + 1))))
        };
        let mesh = Handle(self.level as u32);
        let mut passes = lines.passes();

        if self.halo == Halo::Direct {
            passes = passes.with(isard_core::draw::Pass::Color);
        }
        self.list.clear(passes);
        if self.halo == Halo::Direct {
            self.list
                .push_spans(Material::Network { halo: true }, (mesh, Handle(1)), spans(segments));
        }
        self.list.push_spans(lines, (mesh, Handle(0)), spans(segments));
    }

    /// This frame's draws (`prepare`)
    #[must_use]
    pub fn list(&self) -> &DrawList {
        &self.list
    }

    /// How the halo is drawn this frame
    #[must_use]
    pub fn halo(&self) -> Halo {
        self.halo
    }

    /// The heat map's lines this frame (`Halo::Heat`): the pieces of its level, its spans in view (one part each),
    /// their bindings (the halo's slot of uniforms)
    pub fn heat_draws(&self) -> (&Buffer, impl Iterator<Item = Span> + '_, Bindings<'_>) {
        (
            &self.levels[self.level].pieces,
            self.ranges.iter().map(|&range| Span::instances(range, (0, 4))),
            self.group_bindings(1),
        )
    }

    /// The bindings of the pass of `slot` (0 the lines, 1 the halo)
    fn group_bindings(&self, slot: u32) -> Bindings<'_> {
        Bindings::Network {
            overlay: self.overlay.bindings(),
            network: Group::new(
                &self.uniforms,
                &[
                    Some(self.values.object()),
                    Some(self.edges.object()),
                    Some(self.costs.object()),
                    Some(self.scales.object()),
                    Some(self.ramp.object()),
                ],
            )
            .at(slot * SLOT),
        }
    }
}

/// Its draws: the pieces of a level (`Draw::mesh`), the lines' or the halo's slot of uniforms (`Draw::bindings`)
impl Resources for NetworkLayer {
    fn mesh(&self, draw: &Draw) -> Option<Mesh<'_>> {
        Some(Mesh {
            vertices: Some(&self.levels.get(draw.mesh.0 as usize)?.pieces),
            indices: None,
            instances: None,
            more: None,
            short: false,
        })
    }

    fn bindings(&self, draw: &Draw) -> Option<Bindings<'_>> {
        Some(self.group_bindings(draw.bindings.0))
    }
}
