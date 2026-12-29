//! A fill layer without a GPU: polygons (holes included) filled per feature (color, or a value through the layer's
//! ramp), with a layer opacity: basins, veils, flood areas, a mask with a hole over the rest of the world.
//!
//! Its triangles (`isard_graphic_engine::scene::shapes`) are drawn as they are. On flat ground, into the frame. Over
//! the relief a fill must lie on the ground, hills and valleys alike: it is drawn into the ground's pages composed
//! under it (`isard_graphic_engine::renderer::ground_pages`), each from the page's own view, over the raster layers there;
//! the ground then shows it as it shows them. `page_content` tells the ground what it draws there, `take_pages` gives it
//! the pages to draw into, `prepare` lists them (`stages`).
//!
//! The triangles are cut along a grid fine enough for the layer (`shapes::square_for`) and sorted by square, their
//! order kept within a square (triangles of different squares never overlap): only the squares in view are drawn into
//! the frame, only those reaching into a page into that page.

use crate::Frame;
use glam::DVec2;
use isard_graphic_engine::renderer::draw::{Bindings, Draw, DrawList, Material, Mesh, Pass, Passes, Resources};
use isard_graphic_engine::renderer::feature_tables::{FeatureTables, Layout};
use isard_graphic_engine::renderer::graph::Layering;
use isard_graphic_engine::renderer::graph::Listed;
use isard_graphic_engine::renderer::ground_pages::{GroundPages, LayerPages, PageContent, PageScale, page_zoom};
use isard_graphic_engine::scene::pieces::{Grid, ranges_into};
use isard_graphic_engine::scene::shapes::{self, OwnedPolygons, Pick, Polygons, Vertex, picks_of};
use isard_graphic_engine::scene::{split, world_shift};
use isard_map::camera::visible::{Look, Visible};
use isard_map::map::layer::FrameScene;
use isard_rhi::memory::{Buffer, BufferUse, Gpu};
use isard_rhi::memory::{Group, Handle};

const _: () = assert!(size_of::<Vertex>() == 24);

/// The layer's own uniforms, as `fills.wgsl` reads them: the camera's center (Mercator) in two parts
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct FillUniforms {
    center_hi: [f32; 2],
    center_lo: [f32; 2],
}

/// A fill layer: its triangles sorted by grid square
pub struct FillLayer {
    /// Per-feature style (color, values) and visibility
    pub features: FeatureTables,
    uniforms: Buffer,
    vertices: Buffer,
    indices: Buffer,
    /// Index count of its triangles
    all: u32,
    /// The polygons: the picking tests them
    polygons: OwnedPolygons,
    picks: Vec<Pick>,
    /// Counts its geometries (`set_geometry`): what it drew into the ground's pages is drawn again
    serial: u64,
    /// The grid the triangles are sorted by, and the first index of each square, with the end
    grid: Grid,
    start: Vec<u32>,
    /// The squares in view, kept from frame to frame
    visible: Visible,
    /// What this frame draws: the ranges of its triangles in view
    ranges: Vec<(u32, u32)>,
    list: DrawList,
    /// Over the relief, the ground's pages composed this frame and its list into each
    pages: LayerPages,
}

impl FillLayer {
    /// Triangulates the polygons (Mercator 0-1) and puts them in `gpu`'s memory with the feature of each (index below
    /// `feature_count`)
    ///
    /// # Errors
    ///
    /// When the features need a table past the GPU's largest texture
    pub fn new(gpu: &dyn Gpu, polygons: &Polygons, feature: &[u32], feature_count: usize) -> Result<Self, String> {
        let mut layer = Self {
            features: FeatureTables::new(gpu, feature_count, Layout::FILL)?,
            uniforms: gpu.uniforms(size_of::<FillUniforms>() as u64),
            vertices: gpu.buffer(BufferUse::Vertices, &[]),
            indices: gpu.buffer(BufferUse::Indices, &[]),
            all: 0,
            polygons: OwnedPolygons::default(),
            picks: Vec::new(),
            serial: 0,
            grid: Grid::over(DVec2::ZERO, DVec2::ZERO, 1.0),
            start: vec![0, 0],
            visible: Visible::default(),
            ranges: Vec::new(),
            list: DrawList::default(),
            pages: LayerPages::default(),
        };

        layer.set_geometry(gpu, polygons, feature);

        Ok(layer)
    }

    /// Replaces the polygons; `feature`: the feature of each polygon
    pub fn set_geometry(&mut self, gpu: &dyn Gpu, polygons: &Polygons, feature: &[u32]) {
        let (min, max) = isard_graphic_engine::scene::bounds(polygons.points).unwrap_or((DVec2::ZERO, DVec2::ZERO));
        let square = shapes::square_for(min, max);

        self.polygons = OwnedPolygons::new(polygons);
        self.picks = picks_of(polygons, feature);
        self.serial += 1;

        let mut mesh = shapes::triangulate_with(polygons, square, false);
        let chunks = shapes::chunk(&mut mesh, square);

        // Polygon numbers to features
        for vertex in &mut mesh.vertices {
            vertex.feature = self.picks.get(vertex.feature as usize).map_or(u32::MAX, |p| p.feature);
        }
        self.grid = chunks.grid;
        self.start = chunks.top;
        self.visible.invalidate();
        self.vertices = gpu.buffer(BufferUse::Vertices, bytemuck::cast_slice(&mesh.vertices));
        self.indices = gpu.buffer(BufferUse::Indices, bytemuck::cast_slice(&mesh.indices));
        self.all = mesh.top as u32;
    }

    /// What it draws into the ground's pages over the relief at `zoom`, in place of the frame: its extent, with its
    /// geometry's serial and its style as written (a new geometry or style draws again the pages it reaches into
    /// alone). None while it draws nothing
    #[must_use]
    pub fn page_content(&self, zoom: f64) -> Option<PageContent> {
        if self.all == 0 || !self.features.layer.shows(zoom) {
            return None;
        }

        let max = self.grid.min + DVec2::new(f64::from(self.grid.cols), f64::from(self.grid.rows)) * self.grid.size;

        Some(PageContent {
            pieces: vec![(
                (self.grid.min, max),
                self.serial.rotate_left(32) ^ self.features.drawn_as(page_zoom(zoom)),
            )],
            state: 0,
            ..PageContent::default()
        })
    }

    /// The ground's pages composed this frame under it (`page_content`), for its lists to draw into; none on flat ground
    pub fn take_pages(&mut self, pages: Option<&GroundPages>) {
        self.pages.take(pages);
    }

    /// Lists this frame's draws and writes what they read: on flat ground its squares in view into the frame; over the
    /// relief, into each page of the ground composed this frame (`take_pages`) the squares reaching into it. Whether
    /// it draws
    pub fn prepare(&mut self, frame: &Frame) -> bool {
        self.ranges.clear();
        self.list.clear(Passes::NONE);
        if self.all == 0 || !self.features.layer.shows(frame.camera.zoom) {
            self.pages.take(None);

            return false;
        }

        let camera = frame.camera;
        // The copy of the world the polygons are drawn on, the nearest to the center: beyond the antimeridian too
        let middle =
            self.grid.min + DVec2::new(f64::from(self.grid.cols), f64::from(self.grid.rows)) * self.grid.size / 2.0;
        let shift = world_shift(middle, camera.center);
        let ((xh, xl), (yh, yl)) = (split(camera.center.x - shift), split(camera.center.y));

        frame.gpu.write(
            &self.uniforms,
            0,
            bytemuck::bytes_of(&FillUniforms {
                center_hi: [xh, yh],
                center_lo: [xl, yl],
            }),
        );
        if frame.relief.is_some() {
            self.features
                .prepare(frame.gpu, page_zoom(camera.zoom), frame.pixel_ratio);
            self.list_pages(frame, shift);

            return self.pages.any();
        }
        self.pages.take(None);
        self.features.prepare(frame.gpu, camera.zoom, frame.pixel_ratio);
        self.ranges.extend_from_slice(self.visible.update(
            &self.grid,
            &self.start,
            frame.view,
            Look {
                heights: (0.0, 0.0),
                world_shift: shift,
                margin: 0.0,
                inside_far_plane: true,
            },
        ));
        if self.ranges.is_empty() {
            return false;
        }
        self.list.clear(Passes::NONE.with(Pass::Color).with(Pass::Pick));
        self.list.push(Material::Fills, (Handle(0), Handle(0)), &self.ranges);

        true
    }

    /// Its lists into the frame's pages (`LayerPages`): into each the triangles of the squares reaching into it, as
    /// on flat ground, from the page's view; `shift`: the copy of the world they are drawn on, whole worlds east
    fn list_pages(&mut self, frame: &Frame, shift: f64) {
        // Out of the layer while its lists are made: its grid read meanwhile
        let mut pages = std::mem::take(&mut self.pages);

        pages.begin(
            frame.gpu,
            PageScale {
                // As the polygons' own offsets: the page is on the first copy of the world
                center: frame.camera.center - DVec2::new(shift, 0.0),
                zoom: Some(page_zoom(frame.camera.zoom)),
                pixel_ratio: frame.pixel_ratio,
            },
        );
        for ((min, max), list) in pages.pages() {
            ranges_into(&self.grid.squares_over(min, max), &self.start, &mut self.ranges);
            if !self.ranges.is_empty() {
                list.push(Material::Fills, (Handle(0), Handle(0)), &self.ranges);
            }
        }
        self.ranges.clear();
        self.pages = pages;
    }

    /// This frame's draw into the frame (`prepare`): none over the relief
    #[must_use]
    pub fn list(&self) -> &DrawList {
        &self.list
    }

    /// The lists it draws off the frame, before it: over the relief, one into each page of the ground composed this
    /// frame (`Resources::offscreen`)
    pub fn stages(&self) -> impl Iterator<Item = &DrawList> {
        self.pages.lists()
    }

    /// The feature at `m` (Mercator) at `zoom`: the last polygon drawn holding it, on top
    #[must_use]
    pub fn pick(&self, m: DVec2, zoom: f64) -> Option<u32> {
        if !self.features.layer.shows(zoom) {
            return None;
        }

        let polygons = self.polygons.as_polygons();

        self.picks
            .iter()
            .rev()
            .find(|p| p.holds(&polygons, m))
            .map(|p| p.feature)
    }
}

impl isard_map::map::layer::Layer for FillLayer {
    fn update(&mut self, frame: &crate::Frame<'_>, _loading: &isard_map::map::update::FrameLoading<'_>) -> bool {
        Self::prepare(self, frame);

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

    // Over the relief, it is drawn into the ground's pages; on flat ground into the frame (`prepare`), without a page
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

    fn pick_ground(&self, m: glam::DVec2, zoom: f64) -> Option<(Option<u32>, u32)> {
        self.pick(m, zoom).map(|index| (None, index))
    }

    // Its features' ids drawn for the effects, picked on the CPU or not
    fn has_ids(&self) -> bool {
        true
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }

    fn as_any(&self) -> Option<&dyn std::any::Any> {
        Some(self)
    }
}

/// Its draws: its triangles, its uniforms and its features; into a page, the page's slot from the page's view
impl Resources for FillLayer {
    fn mesh(&self, _: &Draw) -> Option<Mesh<'_>> {
        Some(Mesh {
            vertices: Some(&self.vertices),
            indices: Some(&self.indices),
            instances: None,
            more: None,
            short: false,
        })
    }

    fn bindings(&self, _: &Draw) -> Option<Bindings<'_>> {
        Some(Bindings::Fills {
            fills: Group::new(&self.uniforms, &[]),
            features: self.features.bindings(),
        })
    }

    fn offscreen(&self, list: &DrawList) -> Option<isard_graphic_engine::renderer::graph::Target<'_>> {
        self.pages.target(list)
    }

    fn offscreen_view(&self, list: &DrawList) -> Option<&Buffer> {
        self.pages.view(list)
    }
}
