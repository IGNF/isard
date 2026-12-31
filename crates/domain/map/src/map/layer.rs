//! What the map asks of a layer it holds, whatever shows it: the one contract of a layer. The modules of
//! `isard-layers` implement it; a host (the page's engine, the native application) holds its layers through it and
//! draws the lists they give. Two methods are every layer's (`update`, `lists`), the others those of the layers they
//! concern.
//!
//! A frame asks a layer, in this order: once, what its tasks gave (`take_results`), its tiles' selection (`stream`),
//! their upload (`upload`); for each view drawn (an immersive session draws two), its draws (`update`), then its lists
//! (`dispatches`, `lists`); after the frame, what it may let go (`gpu_bytes`, `unloadable`, `unload`: the map's memory
//! budget, `update::keep_to_budget`).

use super::update::FrameLoading;
use crate::camera::View;
use crate::ground::Raster;
use crate::ground::kept::KeptAltitudes;
use glam::DVec2;
use isard_graphic_engine::renderer::compute::{DispatchList, Dispatched};
use isard_graphic_engine::renderer::frame::{LayerFrame, Scene};
use isard_graphic_engine::renderer::graph::Layering;
use isard_graphic_engine::renderer::ground_pages::{GroundPages, PageContent};
use isard_graphic_engine::renderer::overlay::DrapeStyle;
use isard_graphic_engine::renderer::picking::Nodes;
use isard_graphic_engine::streaming::budgets::Unloadable;
use isard_rhi::memory::Gpu;
use std::any::Any;

/// The scene of a frame seen from the map's camera, which the layers write their lists into (`Layer::lists`)
pub type FrameScene<'a> = Scene<'a, View>;

/// Writes into `scene.layers` the list `layer` draws in the frame, without its lists off the frame (the last one
/// `Layer::lists` writes); whether it has one. What a picking pass and a probe draw: the layers as the frame drew them
pub fn write_frame_list<'a, L: Layer + ?Sized>(layer: &'a L, scene: &mut FrameScene<'a>, layering: Layering) -> bool {
    let before = scene.layers.len();

    layer.lists(scene, layering);

    if scene.layers.len() == before {
        return false;
    }

    let own = scene.layers.pop();

    scene.layers.truncate(before);
    scene.layers.extend(own);
    true
}

/// A layer of the map. The least a new layer provides is `update`, which prepares its draws, and `lists`, which gives
/// them to the frame; `as_any` and `as_any_mut` with them as soon as the application changes it once added (its
/// setters find it by its type). Everything else is what a layer may add, by role, each method with a default saying
/// "not concerned". `custom::CustomLayer` of `isard-layers` is about the least a layer can be, the 3D Tiles layer
/// (`city::tiles3d`) one that loads its own tiles.
pub trait Layer {
    // What a layer must provide

    /// Before a view is drawn: writes its buffers through the GPU's memory (`frame.gpu`) and lists its draws, with the
    /// tiles the steps before gave it. Whether it asks for another frame (still loading, still fading, a clip playing)
    fn update(&mut self, frame: &LayerFrame<'_, View, KeptAltitudes>, loading: &FrameLoading<'_>) -> bool;

    /// Writes its lists into the frame's `scene`, each laid as `layering` says: into `scene.layers` its lists drawn
    /// off the frame (a network's heat map), then, last, its list of the frame (`update`'s). Nothing for a layer
    /// drawn otherwise: by the map's ground (a raster layer), or by its host itself
    fn lists<'a>(&'a self, scene: &mut FrameScene<'a>, layering: Layering);

    // What the application changes of it, and what it is: for a layer with setters

    /// The layer of `isard-layers` it is or wraps, to read
    fn as_any(&self) -> Option<&dyn Any> {
        None
    }

    /// The layer of `isard-layers` it is or wraps, for the map's methods reaching it whatever holds it (a renderer's
    /// wrapper, a native host); none for a layer of its host's alone
    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        None
    }

    // For a layer loading its own tiles: the frame's steps before `update`, then the map's memory budget

    /// The frame's first step, at `now` (ms, the host's clock): takes in what its tasks gave, its tiles queued for
    /// their upload
    fn take_results(&mut self, _now: f64) {}

    /// The frame's selection step: chooses the tiles `view` wants, makes their requests and cancels those no longer
    /// wanted. A layer whose choice depends on what was just uploaded selects at the start of `update` instead (the 3D
    /// Tiles, the point clouds: `docs/contribute/decisions.md`, "The frame")
    fn stream(&mut self, _view: &View, _loading: &FrameLoading<'_>) {}

    /// The frame's upload step: copies its queued tiles to the GPU until `loading.uploads_until`, one at least
    fn upload(&mut self, _gpu: &dyn Gpu, _loading: &FrameLoading<'_>) {}

    /// GPU memory of its tiles (bytes): what the map's budget counts (`update::keep_to_budget`)
    fn gpu_bytes(&self) -> usize {
        0
    }

    /// Its tiles not drawn in `frame`, into `out` with its index among the layers (`layer`): what the map may unload
    /// past its budget
    fn unloadable(&self, _frame: u64, _layer: usize, _out: &mut Vec<Unloadable<(usize, usize)>>) {}

    /// Unloads one of its tiles (`unloadable`'s)
    fn unload(&mut self, _tile: usize) {}

    // How it stands in the scene

    /// Whether it draws a solid surface into the scene's depth at the camera's `zoom`: what is under a screen point is
    /// read from that depth. False for a layer hidden or out of its zooms: the depth is then not made for it
    fn solid(&self, _zoom: f64) -> bool {
        false
    }

    /// Whether it is drawn over the sun's shadows and the night, untouched by them (the labels): with a sun, such
    /// layers are drawn last, in their order, over everything else darkened and lit
    fn above_shadows(&self) -> bool {
        false
    }

    /// Whether it is drawn again on the copies of the world the view reaches (`View::copies`): not a layer laying over
    /// the frame what it drew off it (a point cloud's lit points, splats, a heat map, the page's own drawing), which
    /// would cover the frame twice
    fn repeats_on_world_copies(&self) -> bool {
        true
    }

    /// Whether it needs the solid scene's depth (`FrameImages::scene_depth`): the labels hidden behind the
    /// buildings, the splats. Asked before its `update`, at every frame: without it the layer is given no depth
    fn wants_scene_depth(&self) -> bool {
        false
    }

    /// Whether it carries its own ground (a textured mesh of a city: its streets as its roofs), which a camera
    /// without relief settles on; the layers standing on the map's ground (blocks, models) do not
    fn carries_ground(&self) -> bool {
        false
    }

    /// Its computations of the frame, before its draws (a 3D Tiles layer's splats sorted and projected), and what
    /// their groups bind
    fn dispatches(&self) -> Option<(&DispatchList, &dyn Dispatched)> {
        None
    }

    /// Whether its application draws it itself, before the frame's pass (a page's raw WebGPU layer)
    fn drawn_by_application(&self) -> bool {
        false
    }

    // For a layer whose features are picked

    /// Whether its features can be picked (under the pointer, in a click)
    fn pickable(&self) -> bool {
        false
    }

    /// Whether it draws into the features' ids the effects read
    fn has_ids(&self) -> bool {
        self.pickable()
    }

    /// Its feature at a Mercator position on the ground, for those picked on the CPU (fills), at `zoom`: the tile
    /// holding it in a layer of tiles, and its index there (else in the layer)
    fn pick_ground(&self, _m: DVec2, _zoom: f64) -> Option<(Option<u32>, u32)> {
        None
    }

    /// How the last frame numbered its features in the picking pass, tile after tile, for a layer of tiles: a picking
    /// request keeps it until its answer; None for a layer numbering its features once
    fn pick_nodes(&self) -> Option<Nodes> {
        None
    }

    // For a layer linked to others: a raster draped on its faces, another layer's values

    /// The raster layer draped on its faces (its id), if any
    fn drape(&self) -> Option<u32> {
        None
    }

    /// Drapes a raster layer on its faces (`setDrape`), or none; a layer nothing is draped on keeps none
    fn set_drape(&mut self, _drape: Option<DrapeStyle>) {}

    /// The layer `id` was removed: what this one held of it let go (a link to it: buildings colored by a network)
    fn forget(&mut self, _id: u32) {}

    // For a layer on the ground's tiles, or drawing into the ground's pages

    /// Whether it draws on the ground's tiles of the frame, which are then drawn even with no raster layer nor relief
    /// under it
    fn draws_on_ground(&self) -> bool {
        false
    }

    /// What it draws into the ground's pages at `zoom`, the camera's `bearing` in degrees, in place of the frame (a
    /// vector style's fills and lines, a fill or line layer's over the `relief`: `renderer::ground_pages`); none for most
    /// layers, and for a layer that draws into the frame this time (no page is composed for it then)
    fn page_content(&self, _zoom: f64, _bearing: f64, _relief: bool) -> Option<PageContent> {
        None
    }

    /// The ground's pages composed this frame under it, when it draws into them (`page_content`), before its update
    fn take_pages(&mut self, _pages: Option<&GroundPages>) {}

    /// Whether, named as a raster layer's mask of data, it cuts with its polygons (a vector tile layer): the map draws
    /// them into pages of the ground (`masks::draw_polygon_masks`), a raster layer cutting with its own tiles
    fn cuts_with_polygons(&self) -> bool {
        false
    }

    /// As a mask of polygons: the areas (min, max; Mercator) of the tiles it wants that are still to come, none of
    /// its tiles drawn in their place (the raster layers it cuts wait there). None while its style or its source is
    /// not known: no page of the mask is drawn then
    fn polygons_to_come(&self) -> Option<Vec<(DVec2, DVec2)>> {
        None
    }

    // For a raster layer, which the map's ground draws

    /// The raster layer it is: the map's ground composes the raster layers, and draws the other layers one by one
    fn ground_source(&self) -> Option<&dyn Raster> {
        None
    }

    /// The raster layer it is, to change
    fn ground_source_mut(&mut self) -> Option<&mut dyn Raster> {
        None
    }
}

/// A layer held in a box is a layer: a map whose layers are of several types holds them as `Box<dyn Layer>`. Every
/// method is passed on to the layer inside, none left to its default: a method of `Layer` missing here would answer
/// its default for every boxed layer, so clippy refuses this block while one is missing (`bun run lint`)
#[deny(clippy::missing_trait_methods)]
impl<T: Layer + ?Sized> Layer for Box<T> {
    fn update(&mut self, frame: &LayerFrame<'_, View, KeptAltitudes>, loading: &FrameLoading<'_>) -> bool {
        (**self).update(frame, loading)
    }

    fn lists<'a>(&'a self, scene: &mut FrameScene<'a>, layering: Layering) {
        (**self).lists(scene, layering);
    }

    fn as_any(&self) -> Option<&dyn Any> {
        (**self).as_any()
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        (**self).as_any_mut()
    }

    fn take_results(&mut self, now: f64) {
        (**self).take_results(now);
    }

    fn stream(&mut self, view: &View, loading: &FrameLoading<'_>) {
        (**self).stream(view, loading);
    }

    fn upload(&mut self, gpu: &dyn Gpu, loading: &FrameLoading<'_>) {
        (**self).upload(gpu, loading);
    }

    fn gpu_bytes(&self) -> usize {
        (**self).gpu_bytes()
    }

    fn unloadable(&self, frame: u64, layer: usize, out: &mut Vec<Unloadable<(usize, usize)>>) {
        (**self).unloadable(frame, layer, out);
    }

    fn unload(&mut self, tile: usize) {
        (**self).unload(tile);
    }

    fn solid(&self, zoom: f64) -> bool {
        (**self).solid(zoom)
    }

    fn above_shadows(&self) -> bool {
        (**self).above_shadows()
    }

    fn repeats_on_world_copies(&self) -> bool {
        (**self).repeats_on_world_copies()
    }

    fn wants_scene_depth(&self) -> bool {
        (**self).wants_scene_depth()
    }

    fn carries_ground(&self) -> bool {
        (**self).carries_ground()
    }

    fn dispatches(&self) -> Option<(&DispatchList, &dyn Dispatched)> {
        (**self).dispatches()
    }

    fn drawn_by_application(&self) -> bool {
        (**self).drawn_by_application()
    }

    fn pickable(&self) -> bool {
        (**self).pickable()
    }

    fn has_ids(&self) -> bool {
        (**self).has_ids()
    }

    fn pick_ground(&self, m: DVec2, zoom: f64) -> Option<(Option<u32>, u32)> {
        (**self).pick_ground(m, zoom)
    }

    fn pick_nodes(&self) -> Option<Nodes> {
        (**self).pick_nodes()
    }

    fn drape(&self) -> Option<u32> {
        (**self).drape()
    }

    fn set_drape(&mut self, drape: Option<DrapeStyle>) {
        (**self).set_drape(drape);
    }

    fn forget(&mut self, id: u32) {
        (**self).forget(id);
    }

    fn draws_on_ground(&self) -> bool {
        (**self).draws_on_ground()
    }

    fn page_content(&self, zoom: f64, bearing: f64, relief: bool) -> Option<PageContent> {
        (**self).page_content(zoom, bearing, relief)
    }

    fn take_pages(&mut self, pages: Option<&GroundPages>) {
        (**self).take_pages(pages);
    }

    fn cuts_with_polygons(&self) -> bool {
        (**self).cuts_with_polygons()
    }

    fn polygons_to_come(&self) -> Option<Vec<(DVec2, DVec2)>> {
        (**self).polygons_to_come()
    }

    fn ground_source(&self) -> Option<&dyn Raster> {
        (**self).ground_source()
    }

    fn ground_source_mut(&mut self) -> Option<&mut dyn Raster> {
        (**self).ground_source_mut()
    }
}
