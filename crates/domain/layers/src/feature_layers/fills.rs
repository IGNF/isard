//! A fill layer without a GPU: polygons (holes included) filled per feature (color, or a value through the layer's
//! ramp), with a layer opacity: basins, veils, flood areas, a mask with a hole over the rest of the world.
//!
//! On flat ground the triangles (`isard_graphic_engine::scene::shapes`) are drawn as they are. Over the relief a fill
//! must lie on the ground, hills and valleys alike, at any size: it is drawn as a shadow volume (`Material::Fills {
//! volume }`). Each polygon becomes a prism from below the ground under its square to above it; the faces of the prisms
//! that lie behind the ground are counted in the stencil (z-fail: back faces add, front faces subtract), which leaves a
//! count on exactly the ground inside a prism; the prisms are then drawn once more, coloring the counted pixels and
//! clearing the count. The cost is a few full-screen passes at worst, whatever the relief, and the edges are exact to
//! the pixel.
//!
//! The count says that a pixel's ground lies in a prism, not in which: the first face drawn over it would color it, a
//! neighbour's wall at times in a tilted view. Features of colors of their own (`FeatureTables::varied_colors`), or their
//! ids read by an effect, take their pixel's feature from a pass over the screen before the frame's
//! (`Material::FillFeatures` off the frame, into the layer's image of the canvas's size): the ground point under each pixel
//! (the relief's ground from the camera, `Images::ground_depth`) is found in its square of the grid, then tested
//! against that square's triangles from the last drawn back (`fills.wgsl`'s `fragment_pixel_feature`): as on flat
//! ground, the last polygon drawn on top, the polygons disjoint or overlapping, whatever the relief's height.
//!
//! The triangles are cut along a grid fine enough for the layer (`shapes::square_for`) and sorted by square, their
//! order kept within a square (triangles of different squares never overlap): only the squares in view are drawn, flat
//! or in relief. On flat ground only the top cap is built and uploaded; the prism is, from the polygons the layer keeps,
//! on its first frame in relief.

use crate::Frame;
use glam::DVec2;
use isard_graphic_engine::renderer::draw::{Bindings, Draw, DrawList, Material, Mesh, Pass, Passes, Resources, Span};
use isard_graphic_engine::renderer::feature_tables::{FeatureTables, Layout};
use isard_graphic_engine::scene::pieces::Grid;
use isard_graphic_engine::scene::prisms::prism_heights;
use isard_graphic_engine::scene::prisms::triangle_tables;
use isard_graphic_engine::scene::shapes::{self, OwnedPolygons, Pick, Polygons, Vertex, picks_of, prism_range};
use isard_graphic_engine::scene::split;
use isard_map::camera::visible::Visible;
use isard_rhi::memory::{Buffer, BufferUse, Gpu, Image, Object, Table, TableFormat, TargetFormat};
use isard_rhi::memory::{Group, Handle};

const _: () = assert!(size_of::<Vertex>() == 24);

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

/// The layer's tables: each square's prism heights (`Rg32Float`, written as the relief loads), and in relief the top
/// cap's triangles (`Rgba32Uint`) and each square's range of them (`Rg32Uint`: `triangle_tables`)
struct Tables {
    heights: Table,
    triangles: Table,
    squares: Table,
}

impl Tables {
    /// The tables of `squares` squares and of the `triangles` and `ranges` given
    fn new(gpu: &dyn Gpu, squares: usize, (triangles, ranges): (&[[u32; 4]], &[[u32; 2]])) -> Result<Self, String> {
        let filled = |format, bytes: &[u8], entries: usize| -> Result<Table, String> {
            let table = gpu.table(format, entries)?;

            gpu.write_table(&table, bytes);

            Ok(table)
        };

        Ok(Self {
            heights: gpu.table(TableFormat::Rg32Float, squares)?,
            triangles: filled(
                TableFormat::Rgba32Uint,
                bytemuck::cast_slice(triangles),
                triangles.len(),
            )?,
            squares: filled(TableFormat::Rg32Uint, bytemuck::cast_slice(ranges), ranges.len())?,
        })
    }
}

/// A fill layer: its triangles sorted by grid square (the top cap, then the prism's bottom cap and walls once in relief)
pub struct FillLayer {
    /// Per-feature style (color, values) and visibility
    pub features: FeatureTables,
    uniforms: Buffer,
    vertices: Buffer,
    indices: Buffer,
    /// Index count of the top cap
    all: u32,
    /// The polygons: the prism is built from them in relief, the picking tests them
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
    /// Its tables; the bottom and top of each square's prisms (metres) as written, held to the ground under it, and
    /// the ground's range under each square, by the relief's generation it was read at
    tables: Tables,
    square_heights: Vec<[f32; 2]>,
    ground: Vec<Option<(u64, (f32, f32))>>,
    /// What this frame draws: the ranges of the top cap and of the rest
    ranges: Vec<(u32, u32)>,
    /// Whether this frame wants each pixel's feature over the relief, and the images it reads it with: the relief's
    /// ground from the camera (the frame's), each pixel's feature (its own, `TargetFormat::Ids` at the canvas's size,
    /// kept while the canvas keeps its size)
    wants_varied: bool,
    ground_depth: Option<Object>,
    pixel_features: Option<(Image, (u32, u32))>,
    list: DrawList,
}

impl FillLayer {
    /// Triangulates the polygons (Mercator 0-1) and puts them in `gpu`'s memory with the feature of each (index below
    /// `feature_count`); the prism waits for the first frame in relief
    ///
    /// # Errors
    ///
    /// When the features or the squares need a table past the GPU's largest texture
    pub fn new(gpu: &dyn Gpu, polygons: &Polygons, feature: &[u32], feature_count: usize) -> Result<Self, String> {
        let mut layer = Self {
            features: FeatureTables::new(gpu, feature_count, Layout::FILL)?,
            uniforms: gpu.uniforms(size_of::<FillUniforms>() as u64),
            vertices: gpu.buffer(BufferUse::Vertices, &[]),
            indices: gpu.buffer(BufferUse::Indices, &[]),
            all: 0,
            polygons: OwnedPolygons::default(),
            picks: Vec::new(),
            square: shapes::SQUARE,
            prism: false,
            grid: Grid::over(DVec2::ZERO, DVec2::ZERO, 1.0),
            top_start: vec![0, 0],
            rest_start: vec![0, 0],
            visible: Visible::default(),
            tables: Tables::new(gpu, 1, (&[], &[]))?,
            square_heights: Vec::new(),
            ground: Vec::new(),
            ranges: Vec::new(),
            wants_varied: false,
            ground_depth: None,
            pixel_features: None,
            list: DrawList::default(),
        };

        layer.set_geometry(gpu, polygons, feature);

        Ok(layer)
    }

    /// Replaces the polygons; `feature`: the feature of each polygon
    pub fn set_geometry(&mut self, gpu: &dyn Gpu, polygons: &Polygons, feature: &[u32]) {
        let (min, max) = isard_graphic_engine::scene::bounds(polygons.points).unwrap_or((DVec2::ZERO, DVec2::ZERO));

        self.square = shapes::square_for(min, max);
        self.polygons = OwnedPolygons::new(polygons);
        self.picks = picks_of(polygons, feature);
        self.upload(gpu);
    }

    /// Builds the mesh of the polygons (with the prism once the layer was drawn in relief) and puts it in `gpu`'s
    /// memory
    fn upload(&mut self, gpu: &dyn Gpu) {
        let square = self.square;
        let mut mesh = shapes::triangulate_with(&self.polygons.as_polygons(), square, self.prism);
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

        if let Ok(tables) = Tables::new(gpu, chunks.grid.len(), (&triangles, &ranges)) {
            self.tables = tables;
        }
        self.square_heights = vec![[0.0; 2]; chunks.grid.len()];
        self.ground = vec![None; chunks.grid.len()];
        self.grid = chunks.grid;
        self.top_start = chunks.top;
        self.rest_start = chunks.rest;
        self.visible.invalidate();
        self.vertices = gpu.buffer(BufferUse::Vertices, bytemuck::cast_slice(&mesh.vertices));
        self.indices = gpu.buffer(BufferUse::Indices, bytemuck::cast_slice(&mesh.indices));
        self.all = mesh.top as u32;
    }

    /// Holds the prisms of the squares in view to the ground under each (its lowest and highest, read again as the
    /// relief loads), as the vector tiles' are: their walls and caps cover far less of the screen than the body's
    /// whole range. Whether the table is in use
    fn hold_to_ground(&mut self, frame: &Frame, whole: (f64, f64), exaggeration: f32) -> bool {
        let Some(relief) = frame.relief else {
            return false;
        };
        let generation = relief.pages.pool.generation();
        let whole = (whole.0 * f64::from(exaggeration), whole.1 * f64::from(exaggeration));
        let size = self.grid.size;
        let mut changed = false;

        for &square in self.visible.squares() {
            let s = square as usize;
            let ground = match self.ground.get(s).copied().flatten() {
                Some((read_at, ground)) if read_at == generation => ground,
                _ => {
                    let min = self.grid.min + self.grid.corner(square);
                    let ground = relief.altitudes.height_range(min, min + DVec2::splat(size));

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
            frame
                .gpu
                .write_table(&self.tables.heights, bytemuck::cast_slice(&self.square_heights));
        }

        true
    }

    /// Whether `frame` wants each pixel's feature over the relief
    fn wants_varied(&self, frame: &Frame) -> bool {
        frame.relief.is_some() && (self.features.varied_colors() || frame.effect_ids)
    }

    /// Whether it needs the relief's ground from the camera to draw at `zoom` (`Images::ground_depth`)
    #[must_use]
    pub fn wants_ground_depth(&self, zoom: f64) -> bool {
        self.wants_varied && self.features.layer.shows(zoom)
    }

    /// Lists this frame's draw (its squares in view: the top cap, and the prisms over the relief) and writes what it
    /// reads; whether it waits for the relief's ground to read each pixel's feature (a frame asked)
    pub fn prepare(&mut self, frame: &Frame) -> bool {
        self.ranges.clear();
        self.list.clear(Passes::NONE);
        if self.all == 0 || !self.features.layer.shows(frame.camera.zoom) {
            return false;
        }

        let view = frame.view;
        let volume = frame.relief.is_some();

        if volume && !self.prism {
            self.prism = true;
            self.upload(frame.gpu);
        }

        // The squares in view (the prisms of a volume reach through `prism_range`, and their faces past the far plane
        // still count: kept on it); the fills are drawn where they are, on no other copy of the world
        let exaggeration = frame.relief.map_or(1.0, |relief| relief.exaggeration.max(1.0));
        let (bottom, top) = prism_range(view.body.relief);
        let heights = if volume {
            let scale = view.vertical * f64::from(exaggeration);

            (bottom * scale, top * scale)
        } else {
            (0.0, 0.0)
        };

        self.ranges.extend_from_slice(self.visible.update(
            &self.grid,
            &self.top_start,
            view,
            (heights, 0.0, 0.0, !volume),
        ));
        if self.ranges.is_empty() {
            return false;
        }
        // The bottom caps and the walls too, in relief
        if volume {
            let mut rest = Vec::new();

            isard_graphic_engine::scene::pieces::ranges_into(self.visible.squares(), &self.rest_start, &mut rest);
            self.ranges.extend(rest);
        }

        let held = volume && self.hold_to_ground(frame, (bottom, top), exaggeration);

        self.wants_varied = self.wants_varied(frame);
        self.ground_depth = frame.images.ground_depth.filter(|_| self.wants_varied);
        // Each pixel's feature, at the canvas's size, while the layer wants it and has the relief's ground for it
        if volume && self.ground_depth.is_some() {
            if self.pixel_features.as_ref().is_none_or(|(_, at)| *at != frame.canvas) {
                self.pixel_features = frame
                    .gpu
                    .target(TargetFormat::Ids, frame.canvas)
                    .ok()
                    .map(|image| (image, frame.canvas));
            }
        } else {
            self.pixel_features = None;
        }

        let varied = self.pixel_features.is_some();
        let material = Material::Fills { volume, varied };

        self.list.clear(material.passes());
        self.list.push(material, (Handle(0), Handle(0)), &self.ranges);
        // Drawn first, off the frame: each pixel's feature over the screen
        if varied {
            self.list.passes = self.list.passes.with(Pass::Offscreen);
            self.list.push_spans(
                Material::FillFeatures,
                (Handle(0), Handle(0)),
                [Span::instances((0, 1), (0, 3))],
            );
        }

        let camera = frame.camera;
        let ((xh, xl), (yh, yl)) = (split(camera.center.x), split(camera.center.y));
        let ((gxh, gxl), (gyh, gyl)) = (split(self.grid.min.x), split(self.grid.min.y));

        self.features.prepare(frame.gpu, camera.zoom, frame.pixel_ratio);
        frame.gpu.write(
            &self.uniforms,
            0,
            bytemuck::bytes_of(&FillUniforms {
                center_hi: [xh, yh],
                center_lo: [xl, yl],
                heights: [
                    bottom as f32 * exaggeration,
                    top as f32 * exaggeration,
                    if volume { 1.0 } else { 0.0 },
                    if held { 1.0 } else { 0.0 },
                ],
                inverse: isard_graphic_engine::renderer::view::matrix(&view.inverse),
                screen: [frame.canvas.0 as f32, frame.canvas.1 as f32, 0.0, 0.0],
                grid_min: [gxh, gyh, gxl, gyl],
                grid: [self.grid.size as f32, self.grid.cols as f32, self.grid.rows as f32, 0.0],
            }),
        );

        self.wants_varied && self.ground_depth.is_none()
    }

    /// This frame's draw (`prepare`)
    #[must_use]
    pub fn list(&self) -> &DrawList {
        &self.list
    }

    /// Its group (1): its uniforms, the relief's ground and `pixel_features`, its tables
    fn group(&self, pixel_features: Option<Object>) -> Group<'_> {
        Group::new(
            &self.uniforms,
            &[
                self.ground_depth,
                pixel_features,
                Some(self.tables.heights.object()),
                Some(self.tables.triangles.object()),
                Some(self.tables.squares.object()),
            ],
        )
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
    type Altitudes = crate::relief::kept::KeptAltitudes;

    // Another frame asked while it waits for the relief's ground to read each pixel's feature
    fn update(&mut self, frame: &crate::Frame<'_>, _loading: &isard_map::map::update::FrameLoading<'_>) -> bool {
        Self::prepare(self, frame)
    }

    fn list(
        &self,
    ) -> Option<(
        &isard_graphic_engine::renderer::draw::DrawList,
        &dyn isard_graphic_engine::renderer::draw::Resources,
    )> {
        Some((Self::list(self), self))
    }

    fn wants_ground_depth(&self, zoom: f64) -> bool {
        Self::wants_ground_depth(self, zoom)
    }

    fn pick_ground(&self, m: glam::DVec2, zoom: f64) -> Option<(Option<u32>, u32)> {
        self.pick(m, zoom).map(|index| (None, index))
    }

    // Its features' ids drawn for the effects, picked on the CPU or not
    fn has_ids(&self) -> bool {
        true
    }

    fn scene_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }

    fn scene(&self) -> Option<&dyn std::any::Any> {
        Some(self)
    }
}

/// Its one draw: its triangles, its group and its features
impl Resources for FillLayer {
    fn mesh(&self, draw: &Draw) -> Option<Mesh<'_>> {
        // Each pixel's feature: over the screen, no buffers
        let screen = draw.material == Material::FillFeatures;

        Some(Mesh {
            vertices: (!screen).then_some(&self.vertices),
            indices: (!screen).then_some(&self.indices),
            instances: None,
            more: None,
            short: false,
        })
    }

    fn bindings(&self, draw: &Draw) -> Option<Bindings<'_>> {
        // Each pixel's feature read by the draws over it, not by the pass writing it
        let varied = matches!(draw.material, Material::Fills { varied: true, .. });

        Some(Bindings::Fills {
            fills: self.group(
                self.pixel_features
                    .as_ref()
                    .filter(|_| varied)
                    .map(|(image, _)| image.object()),
            ),
            features: self.features.bindings(),
        })
    }

    fn offscreen(
        &self,
        _: &isard_graphic_engine::renderer::draw::DrawList,
    ) -> Option<isard_graphic_engine::renderer::graph::Target<'_>> {
        self.pixel_features
            .as_ref()
            .map(|(image, _)| isard_graphic_engine::renderer::graph::Target {
                colors: vec![image],
                depth: None,
                layer: 0,
                load_colors: false,
                keep_colors: true,
                depth_ops: isard_rhi::encode::DepthOps::default(),
                mips: &[],
            })
    }
}
