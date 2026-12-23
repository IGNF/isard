//! A line layer without a GPU: polylines styled per feature (color, or a value through the layer's ramp; width as zoom
//! stops), with round caps and joins, dashes and a layer opacity: rivers, outlines, routes, casings (a wider line under
//! another).
//!
//! The geometry is that of the network layer (`isard_graphic_engine::scene::pieces`): each polyline is an edge whose line is its
//! points, cut into pieces sorted by square, so only the squares in view are drawn, and in relief the pieces stand on
//! the ground and the hills hide them. Each piece is a strip built on screen (`Material::Lines`, `lines.wgsl`), wide
//! enough for its round caps: two pieces meeting at a point overlap in a round join. A translucent layer draws through
//! the stencil, so that the overlaps of its joins are not blended twice. Over the relief its pieces are drawn sorted by
//! their parts once sorted (each bucket with the vertices of its parts), else each with the relief's most: the layer
//! sorts them itself once the relief under them settles, their parts drawn and read back by the GPU
//! (`isard_graphic_engine::renderer::parts`, a pass it lists in a list of its own: `parts_list`).

use crate::Frame;
use glam::DVec2;
use isard_graphic_engine::renderer::draw::{Bindings, Draw, DrawList, Material, Mesh, Pass, Passes, Resources, Span};
use isard_graphic_engine::renderer::feature_tables::{FeatureTables, Layout};
use isard_graphic_engine::renderer::overlay::Overlay;
use isard_graphic_engine::renderer::parts::{PartsReading, Reading};
use isard_graphic_engine::scene::pieces::{BUCKETS, Grid, Laid, Piece, by_parts};
use isard_graphic_engine::scene::pieces::{PARTS_STRIDE, RELIEF_SEGMENTS, ranges_into};
use isard_graphic_engine::scene::polylines::{Polylines, line_layer};
use isard_map::camera::visible;
use isard_map::camera::visible::Visible;
use isard_rhi::memory::{Buffer, BufferUse, Gpu, Table, TableFormat};
use isard_rhi::memory::{Group, Handle};

/// Caps of a line's ends (`lines.wgsl`): round
const CAP_ROUND: f32 = 1.0;
/// Frames the relief's generation lasts before the pieces are sorted again for it: not at each of its generations as
/// it comes (sorting a million pieces takes some 15 ms), drawn meanwhile as last sorted
const SETTLED_FRAMES: u32 = 10;

const _: () = assert!(size_of::<Piece>() == 28);

/// The layer's own uniforms, as `lines.wgsl` reads them
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct LineUniforms {
    dash: [f32; 4],
    params: [f32; 4],
}

/// A line layer: its polylines cut into pieces sorted by grid square, a strip each, and the table of their lines
/// (feature, length) that the dashes and styles read
pub struct LineLayer {
    /// Per-feature style (color, width stops, values) and visibility
    pub features: FeatureTables,
    /// Dash and gap lengths, in line widths, then a second pair (0, 0 without); 0: solid
    pub dash: [f32; 4],
    /// Their heights are above the sea, else above the ground
    pub sea: bool,
    overlay: Overlay,
    uniforms: Buffer,
    /// The table of its lines: feature and length of each
    table: Table,
    /// Its pieces, and the heights of their ends when the lines are in space
    pieces: Buffer,
    heights: Option<Buffer>,
    /// Its pieces sorted by their parts over the relief (`set_sorted`): the relief's generation they were sorted at,
    /// and per bucket the first of each square (and the end)
    sorted: Option<(u64, [Vec<u32>; 4])>,
    /// Tells its pieces from the next ones (`set_geometry`): a sorting under way for them is let go
    serial: u64,
    origin: DVec2,
    grid: Grid,
    start: Vec<u32>,
    count: usize,
    /// The squares in view and their pieces, kept from frame to frame
    visible: Visible,
    /// Per bucket, the ranges of its sorted pieces in view (a buffer kept from frame to frame)
    bucket_ranges: [Vec<(u32, u32)>; 4],
    list: DrawList,
    /// The sorting of its pieces by their parts under way, the relief's last generation and the frames it has lasted
    /// (to sort once it settles), and whether it waits for a frame to sort or take them in
    sorting: Option<PartsReading>,
    settling: (u64, u32),
    waits: bool,
    /// The pass drawing its pieces' parts, the frame a sorting starts (`renderer::parts`)
    parts_list: DrawList,
}

impl LineLayer {
    /// Cuts the polylines (Mercator 0-1) into pieces and puts them in `gpu`'s memory with the line table;
    /// `feature_count` features. `heights` (metres, one per point; empty: on the ground) put them in space, above the
    /// sea if `sea`
    ///
    /// # Errors
    ///
    /// When the features or the lines need a table past the GPU's largest texture
    pub fn new(
        gpu: &dyn Gpu,
        geometry: &Polylines,
        (heights, sea): (&[f64], bool),
        feature_count: usize,
    ) -> Result<Self, String> {
        let features = FeatureTables::new(gpu, feature_count, Layout::LINE)?;
        let (built, lines, origin, lifted) = line_layer(geometry, heights);
        let table = filled(gpu, &lines)?;

        Ok(Self {
            features,
            dash: [0.0; 4],
            sea,
            overlay: Overlay::new(gpu),
            uniforms: gpu.uniforms(size_of::<LineUniforms>() as u64),
            table,
            pieces: gpu.buffer(BufferUse::Instances, bytemuck::cast_slice(&built.pieces)),
            heights: lifted.map(|h| gpu.buffer(BufferUse::Instances, bytemuck::cast_slice(&h))),
            sorted: None,
            serial: 0,
            origin,
            count: built.pieces.len(),
            grid: built.grid,
            start: built.start,
            visible: Visible::default(),
            bucket_ranges: Default::default(),
            list: DrawList::default(),
            sorting: None,
            settling: (0, 0),
            waits: false,
            parts_list: DrawList::default(),
        })
    }

    /// Replaces the lines (the styles stay, by feature); `heights` as `new` takes them
    ///
    /// # Errors
    ///
    /// When the lines need a table past the GPU's largest texture: the layer then keeps its lines
    pub fn set_geometry(&mut self, gpu: &dyn Gpu, geometry: &Polylines, heights: &[f64]) -> Result<(), String> {
        let (built, lines, origin, lifted) = line_layer(geometry, heights);

        // The new table first: if it cannot be made, the layer keeps its lines
        self.table = filled(gpu, &lines)?;
        self.pieces = gpu.buffer(BufferUse::Instances, bytemuck::cast_slice(&built.pieces));
        // Sorted again once their parts are read
        self.sorted = None;
        self.serial += 1;
        self.heights = lifted.map(|h| gpu.buffer(BufferUse::Instances, bytemuck::cast_slice(&h)));
        self.origin = origin;
        self.count = built.pieces.len();
        self.grid = built.grid;
        self.start = built.start;
        self.visible.invalidate();
        // The extent changed: a new page table
        self.overlay.invalidate();

        Ok(())
    }

    /// Lists this frame's draw (its pieces in view, drawn in the frame and picked) and writes what it reads; whether it
    /// draws
    pub fn prepare(&mut self, frame: &Frame) -> bool {
        // A sorting read back is taken in before the draw is listed. Listed first, this frame would draw the pieces in
        // their new places with the buckets of the old ones: a piece in a bucket of fewer parts than it needs cuts
        // under the relief and vanishes, and on a still map no frame follows to put it right
        let reading = self.take_sorting(frame.gpu);

        self.parts_list.clear(Passes::NONE);
        self.waits = reading;

        let shows = self.count > 0 && self.features.layer.shows(frame.camera.zoom);
        let relief = frame.relief.is_some();
        // A translucent color too (a feature's, or the ramp's): the joins would show as darker dots
        let material = Material::Lines {
            translucent: self.features.translucent(),
            lifted: self.heights.is_some(),
        };

        self.list.clear(Passes::NONE);
        if !shows {
            return false;
        }

        let look = visible::look(
            self.origin,
            frame.view,
            frame.relief.map(|relief| relief.exaggeration),
            0.0,
        );
        let ranges = self.visible.update(&self.grid, &self.start, frame.view, look).to_vec();

        if ranges.is_empty() {
            return false;
        }
        self.list.clear(material.passes());
        // Over the relief, sorted by their parts: each bucket with the vertices of its parts; else each piece with the
        // relief's most, or one part on flat ground
        match &self.sorted {
            Some((_, starts)) if relief && self.heights.is_none() => {
                for (ranges, starts) in self.bucket_ranges.iter_mut().zip(starts) {
                    ranges_into(self.visible.squares(), starts, ranges);
                }

                let spans = BUCKETS.iter().zip(&self.bucket_ranges).flat_map(|(&parts, ranges)| {
                    let vertices = (parts * PARTS_STRIDE, parts * PARTS_STRIDE + 2 * (parts + 1));

                    ranges.iter().map(move |&range| Span::instances(range, vertices))
                });

                self.list.push_spans(material, (Handle(0), Handle(0)), spans);
            }
            _ => {
                let segments = if relief { RELIEF_SEGMENTS } else { 1 };

                self.list.push_spans(
                    material,
                    (Handle(0), Handle(0)),
                    ranges
                        .iter()
                        .map(|&range| Span::instances(range, (0, 2 * (segments + 1)))),
                );
            }
        }
        self.overlay.prepare(frame, self.origin, self.extent());
        self.features.prepare(frame.gpu, frame.camera.zoom, frame.pixel_ratio);

        let segments = if relief { RELIEF_SEGMENTS } else { 1 };

        frame.gpu.write(
            &self.uniforms,
            0,
            bytemuck::bytes_of(&LineUniforms {
                dash: self.dash,
                params: [segments as f32, CAP_ROUND, 0.0, if self.sea { 1.0 } else { 0.0 }],
            }),
        );
        // Its pieces over the relief sorted by their parts (the relief read from the overlay just prepared)
        self.waits |= self.sort_pieces(frame);

        true
    }

    /// Whether it asks for another frame: a sorting being read back, or its pieces waiting for the relief to settle to
    /// be sorted (nothing else asks for one on a still map)
    #[must_use]
    pub fn waits(&self) -> bool {
        self.waits
    }

    /// The pass drawing its pieces' parts this frame (`renderer::parts`), when a sorting starts
    #[must_use]
    pub fn parts_list(&self) -> &DrawList {
        &self.parts_list
    }

    /// The sorting under way, once read back: its pieces written in their new places with the first of each bucket
    /// (`set_sorted`); whether it is still being read back
    fn take_sorting(&mut self, gpu: &dyn Gpu) -> bool {
        let Some(reading) = &mut self.sorting else {
            return false;
        };
        let laid = match &self.sorted {
            Some((_, starts)) => Laid::ByBucket(starts),
            None => Laid::BySquare(&self.start),
        };
        let sorted = match reading.read(gpu, |parts, pieces: &[Piece]| by_parts(pieces, parts, laid)) {
            Reading::Waiting => return true,
            Reading::Done(sorted) => Some(sorted),
            Reading::Failed => None,
        };
        let of = reading.of();

        self.sorting = None;
        if let Some((pieces, starts)) = sorted {
            self.set_sorted(gpu, of, (&pieces, starts));
        }

        false
    }

    /// Over the relief, its pieces on the ground sorted by their parts: a sorting started once the relief settled since
    /// they were sorted (none under way), its pass listed in `parts_list`; whether they wait to be
    fn sort_pieces(&mut self, frame: &Frame) -> bool {
        let Some(relief) = frame.relief.filter(|_| self.sortable() && self.sorting.is_none()) else {
            return false;
        };
        let generation = relief.pages.pool.generation();

        if self.settling.0 == generation {
            self.settling.1 += 1;
        } else {
            self.settling = (generation, 0);
        }

        let sorted = self.sorted_at();
        let stale = sorted.is_none_or(|at| at != generation);

        if stale && (sorted.is_none() || self.settling.1 >= SETTLED_FRAMES) {
            // A target past the GPU's largest texture: drawn as they are, each piece with the relief's most parts
            self.sorting = PartsReading::start(frame.gpu, (&self.pieces, self.count as u32), (self.serial, generation))
                .ok()
                .flatten();
            if let Some(reading) = &self.sorting {
                self.parts_list.clear(Passes::NONE.with(Pass::Offscreen));
                self.parts_list.push_spans(
                    Material::LineParts { tiles: false },
                    (Handle(0), Handle(0)),
                    [reading.span()],
                );
            }
        }

        stale
    }

    /// This frame's draw (`prepare`)
    #[must_use]
    pub fn list(&self) -> &DrawList {
        &self.list
    }

    /// Mercator bounds of the grid its pieces are sorted by: the extent its overlay reads the relief over
    #[must_use]
    pub fn extent(&self) -> (DVec2, DVec2) {
        let size = DVec2::new(f64::from(self.grid.cols), f64::from(self.grid.rows)) * self.grid.size;

        (self.grid.min, self.grid.min + size)
    }

    /// Whether its pieces stand on the ground over the relief, to be sorted by their parts (not in space, some)
    #[must_use]
    pub fn sortable(&self) -> bool {
        self.heights.is_none() && self.count > 0
    }

    /// Where its pieces lie: by bucket once sorted (the starts of each), else square after square
    #[must_use]
    pub fn laid(&self) -> Laid<'_> {
        match &self.sorted {
            Some((_, starts)) => Laid::ByBucket(starts),
            None => Laid::BySquare(&self.start),
        }
    }

    /// The serial telling its pieces from the next ones (`set_geometry`), which `set_sorted` takes
    #[must_use]
    pub fn serial(&self) -> u64 {
        self.serial
    }

    /// The relief's generation its pieces were sorted at, none before
    #[must_use]
    pub fn sorted_at(&self) -> Option<u64> {
        self.sorted.as_ref().map(|(at, _)| *at)
    }

    /// Its pieces of `serial` sorted by their parts over the relief of `generation` (`by_parts`), written in place, the
    /// first of each square per bucket; let go if they are another serial's
    pub fn set_sorted(
        &mut self,
        gpu: &dyn Gpu,
        (serial, generation): (u64, u64),
        (pieces, starts): (&[Piece], [Vec<u32>; 4]),
    ) {
        if serial != self.serial {
            return;
        }
        gpu.write(&self.pieces, 0, bytemuck::cast_slice(pieces));
        self.sorted = Some((generation, starts));
    }
}

impl isard_map::map::layer::Layer for LineLayer {
    type Altitudes = crate::relief::kept::KeptAltitudes;

    // Another frame asked while its pieces wait to be sorted by their parts over the relief
    fn update(&mut self, frame: &crate::Frame<'_>, _loading: &isard_map::map::update::FrameLoading<'_>) -> bool {
        Self::prepare(self, frame);

        self.waits()
    }

    fn list(
        &self,
    ) -> Option<(
        &isard_graphic_engine::renderer::draw::DrawList,
        &dyn isard_graphic_engine::renderer::draw::Resources,
    )> {
        Some((Self::list(self), self))
    }

    // The pass drawing their parts, a stage of its own
    fn stages(
        &self,
    ) -> Vec<(
        &isard_graphic_engine::renderer::draw::DrawList,
        &dyn isard_graphic_engine::renderer::draw::Resources,
    )> {
        vec![(self.parts_list(), self)]
    }

    fn scene_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }

    fn scene(&self) -> Option<&dyn std::any::Any> {
        Some(self)
    }

    fn pickable(&self) -> bool {
        self.list().passes.has(Pass::Pick)
    }
}

/// The line table (`Rg32Float`: feature and length of each line) in `gpu`'s memory
fn filled(gpu: &dyn Gpu, lines: &[f32]) -> Result<Table, String> {
    let table = gpu.table(TableFormat::Rg32Float, lines.len() / 2)?;

    gpu.write_table(&table, bytemuck::cast_slice(lines));

    Ok(table)
}

/// Its one draw: its pieces (and their heights in space), its overlay, its features, its uniforms and line table
impl Resources for LineLayer {
    fn mesh(&self, _: &Draw) -> Option<Mesh<'_>> {
        Some(Mesh {
            vertices: Some(&self.pieces),
            indices: None,
            instances: self.heights.as_ref(),
            more: None,
            short: false,
        })
    }

    fn bindings(&self, _: &Draw) -> Option<Bindings<'_>> {
        Some(Bindings::Lines {
            overlay: self.overlay.bindings(),
            features: self.features.bindings(),
            lines: Group::new(&self.uniforms, &[Some(self.table.object())]),
        })
    }

    /// The target of its pieces' parts (`parts_list`), while a sorting is under way
    fn offscreen(&self, list: &DrawList) -> Option<isard_graphic_engine::renderer::graph::Target<'_>> {
        self.sorting
            .as_ref()
            .filter(|_| std::ptr::eq(list, &raw const self.parts_list))
            .map(PartsReading::target)
    }
}
