//! Domain · networks — a network layer without a GPU, which does not know which backend draws it: edges between nodes, colored by a value per node (travel time, water depth…).
//!
//! The geometry is put in the GPU's memory once: each edge, straight or along its line, is cut into pieces
//! (`isard_graphic_engine::scene::pieces`), one instance each, sorted by square of a grid over the network; each frame draws only
//! the squares in view. Its lines simplified to half a pixel at a few zooms (`super::levels`): zoomed
//! out, the level of that zoom is drawn, a fraction of the pieces. The nodes of each edge and its costs live in tables,
//! the values of the nodes too: a new set of values is a single upload of 4 bytes per node, and millions of pieces
//! recolor at every mouse move.
//!
//! The value at a point of an edge is worked out per pixel: with costs, the quickest way there, min(t(A) + cost from
//! A, t(B) + cost from B), so an edge reached from both ends shows where the two fronts meet; without, the two values
//! interpolated. An unreached node (negative or 1e30 and above) reaches nothing. The halo (wide, faint, the reached
//! parts only) is drawn directly, wide, before the lines (`Material::Network { halo }`), or as a heat map laid under
//! them where the backend draws into half floats (`prepare`'s `heat`, on flat ground): the lines in view added thin
//! off the frame into a map of `HEAT_SCALE` of the canvas (`Material::NetworkHeat`), blurred by a separable gaussian
//! as wide as the halo (`Material::HeatBlur`, across then down), laid under the lines (`Material::HeatLay`: the mean
//! color, its opacity `1 - exp(-k·weight)` as blended layers grow). It costs the screen's pixels rather than the
//! streets drawn over each other: on a region, the halo's pass from 10–13 ms to 4–5.5 ms (measured when it was chosen,
//! #146). Its blur and opacity fitted to the halo drawn directly over four views. The layer's lists off the frame are
//! its `stages`, each into its target (`Resources::offscreen`).

use super::levels::{level_at, levels};
use super::style::{LineStyle, NetworkStyle};
use super::{check, check_count, clamp_costs, default_ramp, edge_scales};
use crate::Frame;
use glam::DVec2;
use isard_data::style::layer::stops;
use isard_graphic_engine::renderer::draw::{Bindings, Draw, DrawList, Material, Mesh, Pass, Passes, Resources, Span};
use isard_graphic_engine::renderer::feature_tables::RAMP_TEXELS;
use isard_graphic_engine::renderer::graph::Layering;
use isard_graphic_engine::renderer::graph::Listed;
use isard_graphic_engine::renderer::overlay::Overlay;
use isard_graphic_engine::renderer::refusal::Refusal;
use isard_graphic_engine::scene::pieces::RELIEF_SEGMENTS;
use isard_graphic_engine::scene::pieces::{Grid, Lines, Piece};
use isard_graphic_engine::shaders::HEAT_SCALE;
use isard_map::camera::visible;
use isard_map::camera::visible::Visible;
use isard_map::map::layer::FrameScene;
use isard_rhi::memory::{Buffer, BufferUse, Gpu, Image, Table, TableFormat, TargetFormat};
use isard_rhi::memory::{Group, Handle};
use std::rc::Rc;

const _: () = assert!(size_of::<Piece>() == 28);

/// Bytes between the uniforms of the lines and the halo's (WebGPU's offset alignment)
pub const SLOT: u32 = isard_rhi::memory::UNIFORM_SLOT;

/// The uniforms of a pass, as `network.wgsl` reads them
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct NetworkUniforms {
    draw: [f32; 4],
    style: [f32; 4],
    unreached: [f32; 4],
}

/// The heat map's lines' width (texels of the map): isard's own choice, thin before the blur that gives the halo its
/// width
const HEAT_LINE: f64 = 1.5;
/// The blur's sigma, a share of the halo's half width, and the opacity's scale: the least color difference with the
/// halo drawn directly
const SIGMA: f64 = 0.35;
const OPACITY_SCALE: f64 = 0.85;

/// The uniforms of a blur pass or of the laying (`heat.wgsl`'s `Blur`)
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct BlurUniforms {
    step: [i32; 2],
    radius: i32,
    sigma: f32,
    k: f32,
    pad: [f32; 3],
}

/// The width (device pixels of the canvas) of the heat map's lines: `HEAT_LINE` texels, their half width (one more
/// for the antialiasing) in its texels as `fragment_heat` reads it; `prepare`'s `heat` where the backend draws into
/// half floats
#[must_use]
pub fn heat_line_width() -> f64 {
    let half = (HEAT_LINE / 2.0 + 1.0) / HEAT_SCALE;

    2.0 * (half - 1.0)
}

/// A layer's heat map: its two targets (the lines added into the first, blurred across into the second, down back
/// into the first) at `HEAT_SCALE` of the canvas, the uniforms of its blur across, down and its laying (`SLOT` apart),
/// and its lists off the frame (the lines, the blur across, down)
struct HeatMap {
    maps: [Image; 2],
    size: (u32, u32),
    uniforms: Buffer,
    lines: DrawList,
    across: DrawList,
    down: DrawList,
}

/// The handles of the heat map's passes over the screen: its slot of uniforms and its source map
const ACROSS: Handle = Handle(0);
const DOWN: Handle = Handle(1);
const LAY: Handle = Handle(2);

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
    /// The numbers of its current style (`set_style`), and that style's ramp, uploaded again only when it changes
    style: LineStyle,
    ramp: Option<Vec<(f64, String)>>,
    overlay: Overlay,
    /// The uniforms of the lines' pass, then the halo's (`SLOT` apart)
    uniforms: Buffer,
    /// Node values (R32F, shared with the layers colored by them), the nodes of each edge (RG32UI), its costs (RG32F),
    /// its width factor (R32F), the colors of the values (`RAMP_TEXELS` RGBA)
    values: Rc<Table>,
    edges: Table,
    costs: Table,
    scales: Table,
    ramp_table: Table,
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
    /// Its heat map while the halo is one (`Halo::Heat`)
    heat: Option<HeatMap>,
    /// Its targets the GPU refused
    refused: Refusal,
}

impl NetworkLayer {
    /// `mercator`: node positions in Mercator [0, 1] (y towards the south), interleaved; `edges`: node index pairs,
    /// interleaved; `lines`: the line of each edge from A to B (offsets of edge `e`'s points: `start[e] .. start[e +
    /// 1]`, points in Mercator, interleaved). Drawn by the default style, its values interpolated along its edges, until
    /// `set_style` and `set_costs` say otherwise
    ///
    /// # Errors
    ///
    /// When the edges are not node pairs or name a node past the last, the lines are not one an edge, or the nodes or
    /// edges need a table past the GPU's largest texture
    pub fn new(
        gpu: &dyn Gpu,
        mercator: &[f64],
        edges: &[u32],
        lines: Option<(&[u32], &[f64])>,
    ) -> Result<Self, String> {
        let nodes = mercator.len() / 2;

        check(mercator.len(), edges, lines.map(|(start, line)| (start, line.len())))?;

        let edge_count = edges.len() / 2;
        // The points as they came, no copy (millions for a region): pairs of f64 are a DVec2
        let positions: &[DVec2] = bytemuck::cast_slice(&mercator[..nodes * 2]);
        let lines = lines.map(|(start, line)| Lines {
            start,
            points: bytemuck::cast_slice(&line[..line.len() / 2 * 2]),
        });
        let origin = isard_graphic_engine::scene::bounds(positions).map_or(DVec2::ZERO, |(min, max)| (min + max) / 2.0);
        let edge_table = gpu.table(TableFormat::Rg32Uint, edge_count)?;

        gpu.write_table(&edge_table, bytemuck::cast_slice(&edges[..edge_count * 2]));

        let levels: Vec<Level> = levels(positions, edges, lines.as_ref(), origin)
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
        let layer = Self {
            style: NetworkStyle::default().lines(),
            ramp: None,
            overlay: Overlay::new(gpu),
            uniforms: gpu.uniforms(2 * u64::from(SLOT)),
            values: Rc::new(gpu.table(TableFormat::R32Float, nodes)?),
            edges: edge_table,
            costs: gpu.table(TableFormat::Rg32Float, edge_count)?,
            scales: gpu.table(TableFormat::R32Float, edge_count)?,
            ramp_table: gpu.table(TableFormat::Rgba8, RAMP_TEXELS)?,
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
            heat: None,
            refused: Refusal::default(),
        };

        // Unreached until the first values
        layer.set_values(gpu, None)?;
        layer.set_scales(gpu, None)?;
        gpu.write_table(&layer.ramp_table, &default_ramp());

        Ok(layer)
    }

    /// How it is drawn; its ramp's colors to the GPU when they changed
    pub fn set_style(&mut self, gpu: &dyn Gpu, style: &NetworkStyle) {
        self.style = style.lines();
        if self.ramp != style.ramp {
            self.ramp.clone_from(&style.ramp);
            gpu.write_table(&self.ramp_table, &style.ramp_texels().unwrap_or_else(default_ramp));
        }
    }

    /// One value per node, in node order; negative (or 1e30 and above) = unreached. None: every node unreached
    ///
    /// # Errors
    ///
    /// When they are not as many as the nodes
    pub fn set_values(&self, gpu: &dyn Gpu, values: Option<&[f32]>) -> Result<(), String> {
        check_count("values", values, self.nodes)?;
        if let Some(values) = values {
            gpu.write_table(&self.values, bytemuck::cast_slice(values));
        } else {
            gpu.write_table(&self.values, bytemuck::cast_slice(&vec![-1.0f32; self.nodes]));
        }

        Ok(())
    }

    /// Per edge, the cost of travelling it from A to B then from B to A (Infinity: closed that way); None: values
    /// interpolated along the edges
    ///
    /// # Errors
    ///
    /// When they are not two an edge
    pub fn set_costs(&mut self, gpu: &dyn Gpu, costs: Option<&[f32]>) -> Result<(), String> {
        check_count("costs", costs, 2 * self.edge_count)?;
        self.with_costs = costs.is_some();
        if let Some(costs) = costs {
            gpu.write_table(&self.costs, bytemuck::cast_slice(&clamp_costs(costs, self.edge_count)));
        }

        Ok(())
    }

    /// Width factor of each edge (1 for all without)
    ///
    /// # Errors
    ///
    /// When they are not one an edge
    pub fn set_scales(&self, gpu: &dyn Gpu, scales: Option<&[f32]>) -> Result<(), String> {
        check_count("edge widths", scales, self.edge_count)?;
        gpu.write_table(
            &self.scales,
            bytemuck::cast_slice(&edge_scales(scales, self.edge_count)),
        );

        Ok(())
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
    /// halo as a heat map on flat ground (`Halo::Heat`, its lines from `prepare_heat`), none where it cannot
    pub fn prepare(&mut self, frame: &Frame, heat: Option<f64>) {
        self.ranges.clear();
        self.list.clear(Passes::NONE);
        self.halo = Halo::None;
        if self.nodes == 0 || self.levels.is_empty() {
            return;
        }

        let zoom = frame.camera.zoom;
        let look = visible::look(
            self.origin,
            frame.view,
            frame.relief.map(|relief| relief.exaggeration),
            0.0,
        );

        self.level = level_at(self.levels.iter().map(|level| level.max_zoom), zoom);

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
            passes = passes.with(isard_graphic_engine::renderer::draw::Pass::Color);
        }
        self.list.clear(passes);
        if self.halo == Halo::Direct {
            self.list
                .push_spans(Material::Network { halo: true }, (mesh, Handle(1)), spans(segments));
        }
        // The heat map laid under the lines, drawn off the frame before
        if self.halo == Halo::Heat {
            self.list
                .push_spans(Material::HeatLay, (LAY, LAY), [Span::instances((0, 1), (0, 3))]);
        }
        self.list.push_spans(lines, (mesh, Handle(0)), spans(segments));
        if self.halo == Halo::Heat {
            self.prepare_heat(frame);
        } else {
            self.heat = None;
        }
    }

    /// The heat map of the frame: its targets for the canvas (made again when it changed), its blur as wide as the
    /// halo, its lists off the frame (the lines in view, thin: a segment each, the blur across, down)
    fn prepare_heat(&mut self, frame: &Frame) {
        let size = (
            ((f64::from(frame.canvas.0) * HEAT_SCALE).ceil() as u32).max(1),
            ((f64::from(frame.canvas.1) * HEAT_SCALE).ceil() as u32).max(1),
        );

        if self.heat.as_ref().is_none_or(|heat| heat.size != size) {
            let map = || frame.gpu.target(TargetFormat::Heat, size);

            self.heat = None;
            self.heat = self.refused.make(size, || {
                Ok(HeatMap {
                    maps: [map()?, map()?],
                    size,
                    uniforms: frame.gpu.uniforms(3 * u64::from(SLOT)),
                    lines: DrawList::default(),
                    across: DrawList::default(),
                    down: DrawList::default(),
                })
            });
            // A page's map alone draws networks: the module of the services reads their files, without a console
            #[cfg(feature = "layered_map")]
            if let Some(error) = self.refused.take() {
                isard_system::platform::warn(&format!("isard: a network drawn without its halo: {error}"));
            }
        }

        let Some(heat) = &mut self.heat else {
            return;
        };
        // A gaussian fitted to the halo drawn directly (`SIGMA`). A line `HEAT_LINE` wide blurred by it peaks at
        // `HEAT_LINE / (sigma·√(2π))`: brought to `OPACITY_SCALE` times the halo's opacity
        let reach = stops(&self.style.halo, frame.camera.zoom) * frame.pixel_ratio * 0.5 + 1.0;
        let sigma = (SIGMA * reach * HEAT_SCALE).max(0.5);
        let radius = (3.0 * sigma).ceil() as i32;
        let opacity_per_weight =
            OPACITY_SCALE * f64::from(self.style.halo_opacity) * (2.0 * std::f64::consts::PI).sqrt() * sigma
                / HEAT_LINE;

        // The blur across, down, then the laying
        for (slot, step) in [[1, 0], [0, 1], [0, 0]].into_iter().enumerate() {
            let uniforms = BlurUniforms {
                step,
                radius,
                sigma: sigma as f32,
                k: opacity_per_weight as f32,
                pad: [0.0; 3],
            };

            frame.gpu.write(
                &heat.uniforms,
                slot as u64 * u64::from(SLOT),
                bytemuck::bytes_of(&uniforms),
            );
        }

        let off_frame = Passes::NONE.with(Pass::Offscreen);
        let screen = [Span::instances((0, 1), (0, 3))];

        heat.lines.clear(off_frame);
        heat.lines.push_spans(
            Material::NetworkHeat,
            (Handle(self.level as u32), Handle(1)),
            self.ranges.iter().map(|&range| Span::instances(range, (0, 4))),
        );
        heat.across.clear(off_frame);
        heat.across.push_spans(Material::HeatBlur, (ACROSS, ACROSS), screen);
        heat.down.clear(off_frame);
        heat.down.push_spans(Material::HeatBlur, (DOWN, DOWN), screen);
    }

    /// Its lists off the frame, in order, before its own (`list`): the heat map's lines, its blur across and down,
    /// each into its target (`Resources::offscreen`); none without a heat map
    pub fn stages(&self) -> impl Iterator<Item = &DrawList> {
        self.heat
            .as_ref()
            .filter(|_| self.halo == Halo::Heat)
            .into_iter()
            .flat_map(|heat| [&heat.lines, &heat.across, &heat.down])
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
                    Some(self.ramp_table.object()),
                ],
            )
            .at(slot * SLOT),
        }
    }
}

impl isard_map::map::layer::Layer for NetworkLayer {
    // Its halo as a heat map where the GPU draws into half floats, drawn off the frame first
    fn update(&mut self, frame: &crate::Frame<'_>, _loading: &isard_map::map::update::FrameLoading<'_>) -> bool {
        let heat = frame.float_targets.then(heat_line_width);

        Self::prepare(self, frame, heat);

        false
    }

    /// Its lists off the frame, each into its target, then its list of the frame
    fn lists<'a>(&'a self, scene: &mut FrameScene<'a>, layering: Layering) {
        scene.layers.extend(Self::stages(self).map(|list| Listed {
            list,
            resources: self,
            layering,
        }));
        scene.layers.push(Listed {
            list: Self::list(self),
            resources: self,
            layering,
        });
    }

    // Its halo laid over the frame once
    fn repeats_on_world_copies(&self) -> bool {
        false
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }

    fn as_any(&self) -> Option<&dyn std::any::Any> {
        Some(self)
    }

    fn pickable(&self) -> bool {
        self.list().passes.has(Pass::Pick)
    }
}

/// Its draws: the pieces of a level (`Draw::mesh`), the lines' or the halo's slot of uniforms (`Draw::bindings`)
impl Resources for NetworkLayer {
    fn mesh(&self, draw: &Draw) -> Option<Mesh<'_>> {
        // The heat map blurred or laid: over the screen, no buffers
        let screen = matches!(draw.material, Material::HeatBlur | Material::HeatLay);

        Some(Mesh {
            vertices: if screen {
                None
            } else {
                Some(&self.levels.get(draw.mesh.0 as usize)?.pieces)
            },
            indices: None,
            instances: None,
            more: None,
            short: false,
        })
    }

    fn offscreen(&self, list: &DrawList) -> Option<isard_graphic_engine::renderer::graph::Target<'_>> {
        let heat = self.heat.as_ref()?;
        // The lines into the first map, the blur across into the second, down back into the first
        let map = if std::ptr::eq(list, &raw const heat.across) {
            &heat.maps[1]
        } else if std::ptr::eq(list, &raw const heat.lines) || std::ptr::eq(list, &raw const heat.down) {
            &heat.maps[0]
        } else {
            return None;
        };

        Some(isard_graphic_engine::renderer::graph::Target {
            colors: vec![map],
            depth: None,
            layer: 0,
            load_colors: false,
            viewport: None,
            clear_when_empty: false,
            keep_colors: true,
            depth_ops: isard_rhi::encode::DepthOps::default(),
            mips: &[],
        })
    }

    fn bindings(&self, draw: &Draw) -> Option<Bindings<'_>> {
        if matches!(draw.material, Material::HeatBlur | Material::HeatLay) {
            let heat = self.heat.as_ref()?;
            let slot = draw.bindings.0;
            // The blur across reads the lines' map, down the blur across's, the laying the blurred map
            let source = &heat.maps[usize::from(slot == DOWN.0)];

            return Some(Bindings::Heat {
                heat: Group::new(&heat.uniforms, &[None, Some(source.object())]).at(slot * SLOT),
            });
        }

        Some(self.group_bindings(draw.bindings.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use isard_rhi::memory::Numbers;

    #[test]
    fn a_line_past_the_points_given_is_refused() {
        // One edge between two nodes, its line of two points
        let (mercator, points) = ([0.5, 0.35, 0.51, 0.35], [0.5, 0.35, 0.51, 0.35]);
        let network = |start: &[u32], points: &[f64]| {
            NetworkLayer::new(&Numbers::default(), &mercator, &[0, 1], Some((start, points)))
        };

        assert!(network(&[0, 2], &points).is_ok());

        let why = |answer: Result<NetworkLayer, String>| answer.err().expect("refused");

        assert_eq!(
            why(network(&[0, 4], &points)),
            "network line 0 goes from point 0 to point 4, of 2 points"
        );
        assert!(why(network(&[0, 1], &points[..3])).contains("(length 3)"));
    }
}
