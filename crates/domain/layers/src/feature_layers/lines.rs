//! A line layer without a GPU: polylines styled per feature (color, or a value through the layer's ramp; width as zoom
//! stops), with round caps and joins, dashes and a layer opacity: rivers, outlines, routes, casings (a wider line under
//! another).
//!
//! The geometry is that of the network layer (`isard_graphic_engine::scene::pieces`): each polyline is an edge whose line is its
//! points, cut into pieces sorted by square, so only the squares in view are drawn. Each piece is a strip built on
//! screen (`Material::Lines`, `lines.wgsl`), wide enough for its round caps: two pieces meeting at a point overlap in a
//! round join. A translucent layer draws through the stencil, so that the overlaps of its joins are not blended twice.
//!
//! Over the relief its lines on the ground are drawn into the ground's pages composed under them
//! (`isard_graphic_engine::renderer::ground_pages`), each from the page's own view, flat, over the raster layers there: the
//! ground then shows them as it shows those (`page_content`, `take_pages`, `stages`). Only the picking still draws them
//! into the frame there, bent along the ground. The lines in space are drawn into the frame, the hills hiding them.

use crate::Frame;
use glam::DVec2;
use isard_geodesy::crs::lon_lat;
use isard_graphic_engine::renderer::draw::{Bindings, Draw, DrawList, Material, Mesh, Pass, Passes, Resources, Span};
use isard_graphic_engine::renderer::feature_tables::{FeatureTables, Layout};
use isard_graphic_engine::renderer::graph::Layering;
use isard_graphic_engine::renderer::graph::Listed;
use isard_graphic_engine::renderer::ground_pages::{GroundPages, LayerPages, PageContent, PageScale, page_zoom};
use isard_graphic_engine::renderer::overlay::Overlay;
use isard_graphic_engine::scene::pieces::{Grid, Piece, RELIEF_SEGMENTS, ranges_into};
use isard_graphic_engine::scene::polylines::{Polylines, line_layer};
use isard_graphic_engine::scene::world_shift;
use isard_map::camera::visible;
use isard_map::camera::visible::Visible;
use isard_map::ground::AltitudeReference;
use isard_map::map::layer::FrameScene;
use isard_rhi::memory::{Buffer, BufferUse, Gpu, Table, TableFormat};
use isard_rhi::memory::{Group, Handle};

/// Caps of a line's ends (`lines.wgsl`): round
const CAP_ROUND: f32 = 1.0;
/// How far past a page's edges the pieces drawn into it are taken, in page sides: a line along the edge of the page
/// next to it reaches into this one by half its width (16 texels of a page of 512)
const PAGE_MARGIN: f64 = 1.0 / 32.0;
/// The bindings of its draws into the frame, and into a page of the ground (`Draw::bindings`)
const IN_FRAME: Handle = Handle(0);
const IN_PAGE: Handle = Handle(1);

const _: () = assert!(size_of::<Piece>() == 28);

/// The layer's own uniforms, as `lines.wgsl` reads them
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct LineUniforms {
    dash: [f32; 4],
    /// The parts a piece is drawn in, its caps, 1 in a page of the ground (the style's sizes at the page's scale), 1
    /// when its heights are not above the ground
    params: [f32; 4],
}

/// A line layer: its polylines cut into pieces sorted by grid square, a strip each, and the table of their lines
/// (feature, length) that the dashes and styles read
pub struct LineLayer {
    /// Per-feature style (color, width stops, values) and visibility
    pub features: FeatureTables,
    /// Dash and gap lengths, in line widths, then a second pair (0, 0 without); 0: solid
    pub dash: [f32; 4],
    /// What their heights are above
    reference: AltitudeReference,
    overlay: Overlay,
    uniforms: Buffer,
    /// The table of its lines: feature and length of each
    table: Table,
    /// Its pieces, and the heights of their ends when the lines are in space
    pieces: Buffer,
    heights: Option<Buffer>,
    /// What raises those above the sea, for lines that are
    above_sea: Option<AboveSea>,
    /// Counts its geometries (`set_geometry`): what it drew into the ground's pages is drawn again
    serial: u64,
    origin: DVec2,
    grid: Grid,
    start: Vec<u32>,
    count: usize,
    /// The squares in view and their pieces, kept from frame to frame
    visible: Visible,
    list: DrawList,
    /// Over the relief, the ground's pages composed this frame and its list into each, the anchor and the uniforms its
    /// draws there read
    pages: LayerPages,
    page_overlay: Overlay,
    page_uniforms: Buffer,
}

/// The heights of lines above the sea, as given: over a relief whose altitudes are raised by the geoid, the ends of
/// their pieces are raised by it too, once when that relief comes and back when it goes
struct AboveSea {
    /// Metres at both ends of each piece
    heights: Vec<[f32; 2]>,
    /// Both ends of each piece (Mercator, from the layer's origin)
    ends: Vec<[[f32; 2]; 2]>,
    /// Whether those on the GPU are raised
    raised: bool,
}

impl AboveSea {
    fn of(reference: AltitudeReference, pieces: &[Piece], heights: Option<Vec<[f32; 2]>>) -> Option<Self> {
        (reference == AltitudeReference::Sea).then_some(Self {
            heights: heights?,
            ends: pieces.iter().map(|piece| [piece.from, piece.to]).collect(),
            raised: false,
        })
    }

    /// The heights to draw when the relief is raised by the geoid or not; None when they are drawn so already. The
    /// shader multiplies them by the relief's exaggeration, as it does the relief's altitudes
    fn heights_when(&mut self, raised: bool, origin: DVec2) -> Option<Vec<[f32; 2]>> {
        if raised == self.raised {
            return None;
        }

        self.raised = raised;
        if !raised {
            return Some(self.heights.clone());
        }

        let geoid = |[x, y]: [f32; 2]| {
            let at = lon_lat(origin + DVec2::new(f64::from(x), f64::from(y)));

            isard_geodesy::geoid::height(at.x, at.y) as f32
        };

        Some(
            self.heights
                .iter()
                .zip(&self.ends)
                .map(|(&[from, to], &[start, end])| [from + geoid(start), to + geoid(end)])
                .collect(),
        )
    }
}

impl LineLayer {
    /// Cuts the polylines (Mercator 0-1) into pieces and puts them in `gpu`'s memory with the line table;
    /// `feature_count` features. `heights` (metres, one per point; empty: on the ground) put them in space, above
    /// `reference`
    ///
    /// # Errors
    ///
    /// When the features or the lines need a table past the GPU's largest texture
    pub fn new(
        gpu: &dyn Gpu,
        geometry: &Polylines,
        (heights, reference): (&[f64], AltitudeReference),
        feature_count: usize,
    ) -> Result<Self, String> {
        let features = FeatureTables::new(gpu, feature_count, Layout::LINE)?;
        let (built, lines, origin, lifted) = line_layer(geometry, heights);
        let table = filled(gpu, &lines)?;

        Ok(Self {
            features,
            dash: [0.0; 4],
            reference,
            overlay: Overlay::new(gpu),
            uniforms: gpu.uniforms(size_of::<LineUniforms>() as u64),
            table,
            pieces: gpu.buffer(BufferUse::Instances, bytemuck::cast_slice(&built.pieces)),
            heights: lifted
                .as_ref()
                .map(|h| gpu.buffer(BufferUse::Instances, bytemuck::cast_slice(h))),
            above_sea: AboveSea::of(reference, &built.pieces, lifted),
            serial: 0,
            origin,
            count: built.pieces.len(),
            grid: built.grid,
            start: built.start,
            visible: Visible::default(),
            list: DrawList::default(),
            pages: LayerPages::default(),
            page_overlay: Overlay::new(gpu),
            page_uniforms: gpu.uniforms(size_of::<LineUniforms>() as u64),
        })
    }

    /// Replaces the lines (the styles stay, by feature); `heights` and `reference` as `new` takes them
    ///
    /// # Errors
    ///
    /// When the lines need a table past the GPU's largest texture: the layer then keeps its lines
    pub fn set_geometry(
        &mut self,
        gpu: &dyn Gpu,
        geometry: &Polylines,
        (heights, reference): (&[f64], AltitudeReference),
    ) -> Result<(), String> {
        let (built, lines, origin, lifted) = line_layer(geometry, heights);

        // The new table first: if it cannot be made, the layer keeps its lines
        self.table = filled(gpu, &lines)?;
        self.pieces = gpu.buffer(BufferUse::Instances, bytemuck::cast_slice(&built.pieces));
        self.serial += 1;
        self.heights = lifted
            .as_ref()
            .map(|h| gpu.buffer(BufferUse::Instances, bytemuck::cast_slice(h)));
        self.reference = reference;
        self.above_sea = AboveSea::of(reference, &built.pieces, lifted);
        self.origin = origin;
        self.count = built.pieces.len();
        self.grid = built.grid;
        self.start = built.start;
        self.visible.invalidate();
        // The extent changed: a new page table
        self.overlay.invalidate();

        Ok(())
    }

    /// Whether its lines over the relief are drawn into the ground's pages: those on the ground
    fn draws_into_pages(&self, relief: bool) -> bool {
        relief && self.heights.is_none()
    }

    /// What it draws into the ground's pages over the relief at `zoom`, in place of the frame: its extent, with its
    /// geometry's serial and its style as written and at the zoom's step (a new geometry or style, another step of
    /// the zoom draw again the pages it reaches into alone). None while it draws nothing there (in space, hidden)
    #[must_use]
    pub fn page_content(&self, zoom: f64) -> Option<PageContent> {
        if self.count == 0 || !self.draws_into_pages(true) || !self.features.layer.shows(zoom) {
            return None;
        }

        let mut state = std::collections::hash_map::DefaultHasher::new();

        std::hash::Hash::hash(
            &(
                self.serial,
                self.features.drawn_as(page_zoom(zoom)),
                self.dash.map(f32::to_bits),
            ),
            &mut state,
        );

        Some(PageContent {
            pieces: vec![(self.extent(), std::hash::Hasher::finish(&state))],
            state: 0,
            ..PageContent::default()
        })
    }

    /// The ground's pages composed this frame under it (`page_content`), for its lists to draw into; none on flat ground
    pub fn take_pages(&mut self, pages: Option<&GroundPages>) {
        self.pages.take(pages);
    }

    /// Lists this frame's draws and writes what they read: its pieces in view into the frame, drawn and picked; over
    /// the relief those on the ground are drawn into the pages of the ground composed this frame (`take_pages`), and
    /// only picked in the frame. Whether it draws
    pub fn prepare(&mut self, frame: &Frame) -> bool {
        let shows = self.count > 0 && self.features.layer.shows(frame.camera.zoom);
        let relief = frame.relief.is_some();
        let into_pages = self.draws_into_pages(relief);
        // A translucent color too (a feature's, or the ramp's): the joins would show as darker dots
        let material = Material::Lines {
            translucent: self.features.translucent(),
            lifted: self.heights.is_some(),
        };

        self.list.clear(Passes::NONE);
        if !shows || !into_pages {
            self.pages.take(None);
        }
        if !shows {
            return false;
        }

        let zoom = if into_pages {
            page_zoom(frame.camera.zoom)
        } else {
            frame.camera.zoom
        };
        let segments = if relief { RELIEF_SEGMENTS } else { 1 };
        let uniforms = |segments: u32, page: bool| LineUniforms {
            dash: self.dash,
            params: [
                segments as f32,
                CAP_ROUND,
                if page { 1.0 } else { 0.0 },
                if self.reference == AltitudeReference::Ground {
                    0.0
                } else {
                    1.0
                },
            ],
        };

        let raised = frame.relief.is_some_and(|relief| relief.raised_by_geoid);

        if let Some(heights) = self
            .above_sea
            .as_mut()
            .and_then(|above| above.heights_when(raised, self.origin))
        {
            self.heights = Some(frame.gpu.buffer(BufferUse::Instances, bytemuck::cast_slice(&heights)));
        }

        self.features.prepare(frame.gpu, zoom, frame.pixel_ratio);
        frame
            .gpu
            .write(&self.uniforms, 0, bytemuck::bytes_of(&uniforms(segments, false)));
        if into_pages {
            frame
                .gpu
                .write(&self.page_uniforms, 0, bytemuck::bytes_of(&uniforms(1, true)));
            self.list_pages(frame, material);
        }

        let look = visible::look(
            self.origin,
            frame.view,
            frame.relief.map(|relief| relief.exaggeration),
            0.0,
        );
        let ranges = self.visible.update(&self.grid, &self.start, frame.view, look);

        if ranges.is_empty() {
            return into_pages && self.pages.any();
        }
        // In the pages, the frame only picks them: bent along the ground, each piece with the relief's most parts
        self.list.clear(if into_pages {
            Passes::NONE.with(Pass::Pick)
        } else {
            Passes::NONE.with(Pass::Color).with(Pass::Pick)
        });
        self.list.push_spans(
            material,
            (Handle(0), IN_FRAME),
            ranges
                .iter()
                .map(|&range| Span::instances(range, (0, 2 * (segments + 1)))),
        );
        self.overlay.prepare(frame, self.origin, self.extent());

        true
    }

    /// Its lists into the frame's pages (`LayerPages`): into each the pieces of the squares reaching into it and
    /// round it (`PAGE_MARGIN`), in one part each, flat, from the page's view
    fn list_pages(&mut self, frame: &Frame, material: Material) {
        // Out of the layer while its lists are made: its grid read meanwhile
        let mut pages = std::mem::take(&mut self.pages);
        let mut ranges = Vec::new();

        pages.begin(
            frame.gpu,
            PageScale {
                // As the lines' own offsets (`camera_offset`): the page is on the first copy of the world
                center: frame.camera.center - DVec2::new(world_shift(self.origin, frame.camera.center), 0.0),
                zoom: Some(page_zoom(frame.camera.zoom)),
                pixel_ratio: frame.pixel_ratio,
            },
        );
        for ((min, max), list) in pages.pages() {
            let margin = (max - min) * PAGE_MARGIN;

            ranges_into(
                &self.grid.squares_over(min - margin, max + margin),
                &self.start,
                &mut ranges,
            );
            list.push_spans(
                material,
                (Handle(0), IN_PAGE),
                ranges.iter().map(|&range| Span::instances(range, (0, 4))),
            );
        }
        if pages.any() {
            self.page_overlay
                .prepare_page(frame.gpu, &frame.camera, self.origin, pages.side());
        }
        self.pages = pages;
    }

    /// The lists it draws off the frame, before it: over the relief, one into each page of the ground composed this
    /// frame (`Resources::offscreen`)
    pub fn stages(&self) -> impl Iterator<Item = &DrawList> {
        self.pages.lists()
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
}

impl isard_map::map::layer::Layer for LineLayer {
    fn update(&mut self, frame: &crate::Frame<'_>, _loading: &isard_map::map::update::FrameLoading<'_>) -> bool {
        Self::prepare(self, frame);

        false
    }

    // On flat ground it draws into the frame (`prepare`): no page composed for it
    fn page_content(
        &self,
        zoom: f64,
        _bearing: f64,
        relief: bool,
    ) -> Option<isard_graphic_engine::renderer::ground_pages::PageContent> {
        relief.then(|| Self::page_content(self, zoom)).flatten()
    }

    fn take_pages(&mut self, pages: Option<&isard_graphic_engine::renderer::ground_pages::GroundPages>) {
        Self::take_pages(self, pages);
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

/// The line table (`Rg32Float`: feature and length of each line) in `gpu`'s memory
fn filled(gpu: &dyn Gpu, lines: &[f32]) -> Result<Table, String> {
    let table = gpu.table(TableFormat::Rg32Float, lines.len() / 2)?;

    gpu.write_table(&table, bytemuck::cast_slice(lines));

    Ok(table)
}

/// Its draws: its pieces (and their heights in space), its overlay, its features, its uniforms and line table; into
/// a page, the page's anchor and uniforms, the page's slot from the page's view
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

    fn bindings(&self, draw: &Draw) -> Option<Bindings<'_>> {
        let (overlay, uniforms) = if draw.bindings == IN_PAGE {
            (&self.page_overlay, &self.page_uniforms)
        } else {
            (&self.overlay, &self.uniforms)
        };

        Some(Bindings::Lines {
            overlay: overlay.bindings(),
            features: self.features.bindings(),
            lines: Group::new(uniforms, &[Some(self.table.object())]),
        })
    }

    fn offscreen(&self, list: &DrawList) -> Option<isard_graphic_engine::renderer::graph::Target<'_>> {
        self.pages.target(list)
    }

    fn offscreen_view(&self, list: &DrawList) -> Option<&Buffer> {
        self.pages.view(list)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heights_above_the_sea_are_raised_with_the_relief() {
        // From Paris to Marseille: 43.80 and 48.96 m from PROJ's fr_ign_RAF20.tif (`cct`)
        let origin = isard_geodesy::crs::mercator(2.35, 48.85);
        let marseille = (isard_geodesy::crs::mercator(5.37, 43.3) - origin).as_vec2();
        let piece = Piece {
            to: marseille.to_array(),
            ..Piece::default()
        };
        let mut above =
            AboveSea::of(AltitudeReference::Sea, &[piece], Some(vec![[100.0, 200.0]])).expect("above the sea");

        assert_eq!(above.heights_when(false, origin), None);

        let raised = above.heights_when(true, origin).expect("raised");

        assert!((raised[0][0] - (100.0 + 43.80)).abs() < 0.2, "{raised:?}");
        assert!((raised[0][1] - (200.0 + 48.96)).abs() < 0.2, "{raised:?}");
        // Once, then back as given
        assert_eq!(above.heights_when(true, origin), None);
        assert_eq!(above.heights_when(false, origin), Some(vec![[100.0, 200.0]]));
        assert!(AboveSea::of(AltitudeReference::Ellipsoid, &[piece], Some(vec![[1.0, 2.0]])).is_none());
    }
}
