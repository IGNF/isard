//! A line layer without a GPU: polylines styled per feature (color, or a value through the layer's ramp; width as zoom
//! stops), with round caps and joins, dashes and a layer opacity: rivers, outlines, routes, casings (a wider line under
//! another).
//!
//! The geometry is that of the network layer (`isard_graphic_engine::scene::pieces`): each polyline is an edge whose line is its
//! points, cut into pieces sorted by square, so only the squares in view are drawn, and in relief the pieces stand on
//! the ground and the hills hide them. Each piece is a strip built on screen (`Material::Lines`, `lines.wgsl`), wide
//! enough for its round caps: two pieces meeting at a point overlap in a round join. A translucent layer draws through
//! the stencil, so that the overlaps of its joins are not blended twice. Over the relief its pieces are drawn sorted by
//! their parts once a backend sorted them (`set_sorted`: each bucket with the vertices of its parts), else each with
//! the relief's most.

use crate::Frame;
use glam::DVec2;
use isard_graphic_engine::renderer::feature_tables::{FeatureTables, Layout};
use isard_graphic_engine::renderer::draw::{Bindings, Draw, DrawList, Material, Mesh, Pass, Passes, Resources, Span};
use isard_graphic_engine::renderer::overlay::Overlay;
use isard_graphic_engine::scene::pieces::{BUCKETS, Grid, Piece};
use isard_graphic_engine::scene::pieces::{PARTS_STRIDE, RELIEF_SEGMENTS, ranges_into};
use isard_graphic_engine::scene::polylines::{Polylines, line_layer};
use isard_map::camera::visible;
use isard_map::camera::visible::Visible;
use isard_rhi::memory::{Buffer, BufferUse, Gpu, Table, TableFormat};
use isard_rhi::memory::{Group, Handle};

/// Caps of a line's ends (`lines.wgsl`): round
const CAP_ROUND: f32 = 1.0;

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

        true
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

    /// Its pieces, as a backend sorts them; the serial telling them from the next ones
    #[must_use]
    pub fn pieces(&self) -> (&Buffer, u64) {
        (&self.pieces, self.serial)
    }

    /// Where its pieces lie: by bucket once sorted (the starts of each), else square after square
    #[must_use]
    pub fn laid(&self) -> isard_graphic_engine::scene::pieces::Laid<'_> {
        match &self.sorted {
            Some((_, starts)) => isard_graphic_engine::scene::pieces::Laid::ByBucket(starts),
            None => isard_graphic_engine::scene::pieces::Laid::BySquare(&self.start),
        }
    }

    /// The relief's generation its pieces were sorted at, none before
    #[must_use]
    pub fn sorted_at(&self) -> Option<u64> {
        self.sorted.as_ref().map(|(at, _)| *at)
    }

    /// Its pieces of `serial` sorted by their parts over the relief of `generation` (`isard_graphic_engine::scene::pieces::
    /// by_parts`), written in place, the first of each square per bucket; let go if they are another serial's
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

    /// The overlay its sorting reads the relief through
    #[must_use]
    pub fn overlay(&self) -> &Overlay {
        &self.overlay
    }
}

impl isard_map::map::layers::Layer for LineLayer {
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
}
