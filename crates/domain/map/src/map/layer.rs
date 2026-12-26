//! What the map asks of a layer it holds, whatever shows it: the one contract of a layer. The modules of
//! `isard-layers` implement it; a host (the page's engine, the native application) holds its layers through it and
//! draws the lists they give. Every method has a default, so that a layer says only what it does.
//!
//! A frame asks a layer three things, in this order: its update (`update`: what the view needs loaded, its buffers
//! written, its draws listed), its lists (`dispatches`, `lists`), and after the frame what it may let go
//! (`held`, `unloadable`, `unload`: the map's memory budget, `update::keep_to_budget`).

use super::update::FrameLoading;
use crate::camera::View;
use crate::ground::Raster;
use crate::ground::kept::KeptAltitudes;
use glam::DVec2;
use isard_graphic_engine::renderer::compute::{DispatchList, Dispatched};
use isard_graphic_engine::renderer::draping::{ComposedPages, Overlaid};
use isard_graphic_engine::renderer::frame::{LayerFrame, Scene};
use isard_graphic_engine::renderer::graph::Layering;
use isard_graphic_engine::renderer::overlay::DrapeStyle;
use isard_graphic_engine::renderer::picking::Nodes;
use isard_graphic_engine::streaming::budgets::Unloadable;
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

    let own = scene.layers.swap_remove(scene.layers.len() - 1);

    scene.layers.truncate(before);
    scene.layers.push(own);
    true
}

/// A layer of the map
pub trait Layer {
    /// Before a frame: loads what the view needs, writes its buffers through the GPU's memory (`frame.gpu`) and lists
    /// its draws, within the map's budgets (`loading`). Whether it asks for another frame (still loading, still
    /// fading, a clip playing)
    fn update(&mut self, _frame: &LayerFrame<'_, View, KeptAltitudes>, _loading: &FrameLoading<'_>) -> bool {
        false
    }

    /// Its computations of the frame, before its draws (a 3D Tiles layer's splats sorted and projected), and what
    /// their groups bind
    fn dispatches(&self) -> Option<(&DispatchList, &dyn Dispatched)> {
        None
    }

    /// Writes its lists into the frame's `scene`, each laid as `layering` says: into `scene.layers` its lists drawn
    /// off the frame (a network's heat map), then, last, its list of the frame (`update`'s). Nothing for a layer its
    /// host draws itself
    fn lists<'a>(&'a self, _scene: &mut FrameScene<'a>, _layering: Layering) {}

    /// The layer `id` was removed: what this one held of it let go (a link to it: buildings colored by a network)
    fn forget(&mut self, _id: u32) {}

    /// The raster layer draped on its faces (its id), if any
    fn drape(&self) -> Option<u32> {
        None
    }

    /// Drapes a raster layer on its faces (`setDrape`), or none; a layer nothing is draped on keeps none
    fn set_drape(&mut self, _drape: Option<DrapeStyle>) {}

    /// Whether its features can be picked (under the pointer, in a click)
    fn pickable(&self) -> bool {
        false
    }

    /// Shows the placement of its labels worked out over several frames, once every layer's is whole
    fn commit_placement(&mut self) {}

    /// Forgets a placement of its labels left under way (another one starts)
    fn forget_placement(&mut self) {}

    /// Whether it is drawn over the sun's shadows and the night, untouched by them (the labels): with a sun, such
    /// layers are drawn last, in their order, over everything else darkened and lit
    fn above_shadows(&self) -> bool {
        false
    }

    /// Whether it draws a solid surface into the scene's depth: what is under a screen point is read from that depth
    fn solid(&self) -> bool {
        false
    }

    /// Whether its application draws it itself, before the frame's pass (a page's raw WebGPU layer)
    fn draws_page(&self) -> bool {
        false
    }

    /// Whether it carries its own ground (a textured mesh of a city: its streets as its roofs), which a camera
    /// without relief settles on; the layers standing on the map's ground (blocks, models) do not
    fn carries_ground(&self) -> bool {
        false
    }

    /// Whether it needs the depth of the relief's ground to draw at this zoom (`FrameImages::ground_depth`: the
    /// patterns of fills over the relief, the ground under each pixel)
    fn wants_ground_depth(&self, _zoom: f64) -> bool {
        false
    }

    /// What it draws into the ground's pages at `zoom`, the camera's `bearing` in degrees, in place of the frame (a
    /// vector style's fills and lines, a fill or line layer's over the `relief`: `renderer::draping`); none for most
    /// layers, and for a layer that draws into the frame this time (no page is composed for it then)
    fn overlaid(&self, _zoom: f64, _bearing: f64, _relief: bool) -> Option<Overlaid> {
        None
    }

    /// The ground's pages composed this frame under it, when it draws into them (`overlaid`), before its update
    fn take_pages(&mut self, _pages: Option<&ComposedPages>) {}

    /// Whether it needs the solid scene's depth (`FrameImages::scene_depth`): the labels hidden behind the buildings
    fn wants_scene_depth(&self) -> bool {
        false
    }

    /// GPU memory of its tiles (bytes): what the map's budget counts (`update::keep_to_budget`)
    fn held(&self) -> usize {
        0
    }

    /// Its tiles not drawn in `frame`, into `out` with its index among the layers (`layer`): what the map may unload
    /// past its budget
    fn unloadable(&self, _frame: u64, _layer: usize, _out: &mut Vec<Unloadable<(usize, usize)>>) {}

    /// Unloads one of its tiles (`unloadable`'s)
    fn unload(&mut self, _tile: usize) {}

    /// Shows it in these columns of the canvas only (device pixels: its side of a swipe); a layer the swipe does not
    /// cut by itself keeps none
    fn set_columns(&mut self, _columns: [f32; 2]) {}

    /// The frame is submitted: what it copied into the GPU's memory this frame is let go (a raster's decoded images,
    /// kept outside the wasm heap until then)
    fn frame_drawn(&mut self) {}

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

    /// Whether it is drawn again on the copies of the world the view reaches (`View::copies`): not a layer laying over
    /// the frame what it drew off it (a point cloud's lit points, splats, a heat map, the page's own drawing), which
    /// would cover the frame twice
    fn repeats(&self) -> bool {
        true
    }

    /// Whether it draws on the ground's tiles of the frame, which are then drawn even with no raster layer nor relief
    /// under it
    fn draws_on_ground(&self) -> bool {
        false
    }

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

    /// The raster layer it is: the map's ground composes the raster layers, and draws the other layers one by one
    fn ground_source(&self) -> Option<&dyn Raster> {
        None
    }

    /// The raster layer it is, to change
    fn ground_source_mut(&mut self) -> Option<&mut dyn Raster> {
        None
    }

    /// The layer of `isard-layers` it is or wraps, for the map's methods reaching it whatever holds it (a renderer's
    /// wrapper, a native host); none for a layer of its host's alone
    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        None
    }

    /// The layer of `isard-layers` it is or wraps, to read
    fn as_any(&self) -> Option<&dyn Any> {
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

    fn dispatches(&self) -> Option<(&DispatchList, &dyn Dispatched)> {
        (**self).dispatches()
    }

    fn lists<'a>(&'a self, scene: &mut FrameScene<'a>, layering: Layering) {
        (**self).lists(scene, layering);
    }

    fn forget(&mut self, id: u32) {
        (**self).forget(id);
    }

    fn drape(&self) -> Option<u32> {
        (**self).drape()
    }

    fn set_drape(&mut self, drape: Option<DrapeStyle>) {
        (**self).set_drape(drape);
    }

    fn pickable(&self) -> bool {
        (**self).pickable()
    }

    fn commit_placement(&mut self) {
        (**self).commit_placement();
    }

    fn forget_placement(&mut self) {
        (**self).forget_placement();
    }

    fn above_shadows(&self) -> bool {
        (**self).above_shadows()
    }

    fn solid(&self) -> bool {
        (**self).solid()
    }

    fn draws_page(&self) -> bool {
        (**self).draws_page()
    }

    fn carries_ground(&self) -> bool {
        (**self).carries_ground()
    }

    fn wants_ground_depth(&self, zoom: f64) -> bool {
        (**self).wants_ground_depth(zoom)
    }

    fn overlaid(&self, zoom: f64, bearing: f64, relief: bool) -> Option<Overlaid> {
        (**self).overlaid(zoom, bearing, relief)
    }

    fn take_pages(&mut self, pages: Option<&ComposedPages>) {
        (**self).take_pages(pages);
    }

    fn wants_scene_depth(&self) -> bool {
        (**self).wants_scene_depth()
    }

    fn held(&self) -> usize {
        (**self).held()
    }

    fn unloadable(&self, frame: u64, layer: usize, out: &mut Vec<Unloadable<(usize, usize)>>) {
        (**self).unloadable(frame, layer, out);
    }

    fn unload(&mut self, tile: usize) {
        (**self).unload(tile);
    }

    fn set_columns(&mut self, columns: [f32; 2]) {
        (**self).set_columns(columns);
    }

    fn frame_drawn(&mut self) {
        (**self).frame_drawn();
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

    fn repeats(&self) -> bool {
        (**self).repeats()
    }

    fn draws_on_ground(&self) -> bool {
        (**self).draws_on_ground()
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

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        (**self).as_any_mut()
    }

    fn as_any(&self) -> Option<&dyn Any> {
        (**self).as_any()
    }
}
