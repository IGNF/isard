//! A map's frame, the same on every host (the page's engine on wgpu, the native application on wgpu or Metal), from the
//! results taken in to the nodes the renderer draws. In the file's order:
//!
//! - `ViewFrame::run` is the frame, its steps one after the other in the decided order
//!   (`docs/contribute/decisions.md`, "The frame"): the results of the tasks that finished, the changes, the tiles'
//!   selection, their uploads within the frame's budget, the labels, the draw, then the purge;
//! - `ViewFrame::draw_view` draws one view of it: the camera's, or each eye's of an immersive session, which runs the
//!   steps itself;
//! - `MapView`'s methods are what each step does to the map and its layers;
//! - `LayerPreparation::prepare_layers` goes through the layers from the bottom up, and gives the steps to draw;
//! - `MapView::scene` assembles what they drew into the scene, whose nodes the host's renderer draws
//!   (`isard_graphic_engine::renderer::frame`).
//!
//! What a host alone knows is asked through `super::view_host::ViewHost`: where the frame goes, its clock and its
//! wake-ups, the layers and the effects it draws itself, the images it holds, the things it moves before a frame. The
//! view's state, its settings and what a frame prepares beside the layers (the targets, the shadows, the analyses) are
//! in `super::view`.

use super::host::LayersHost;
use super::view::{MapView, Swipe};
use super::view_host::{FrameNodes, HostFrame, OwnLayers, OwnUpdate, ViewHost};
use super::{LayeredMap, Layers};
use crate::backdrop;
use crate::labels::placing::{Placement, Placing};
use crate::lidar::layer::upload_next_node;
use crate::relief::ground_layer::GroundLayer;
use crate::relief::layer::ReliefLayer;
use crate::vector_tiles::loading::StreamAt;
use crate::vector_tiles::loading::labels::{LabelImages, LabelsAt};
use crate::xyz::host::RasterHost;
use crate::xyz::layer::{UNCLIPPED, as_raster, as_raster_mut};
use isard_analysis::visibility::probe::{CameraProbes, ProbeQueue};
use isard_graphic_engine::renderer::compute::{DispatchList, Dispatched};
use isard_graphic_engine::renderer::custom::ground::OverGround;
use isard_graphic_engine::renderer::depth_copy::DepthCopy;
use isard_graphic_engine::renderer::draw::{DrawList, Pass, Passes, Placeholder, Resources};
use isard_graphic_engine::renderer::frame::{FrameImages, LayerFrame, Scene, SceneAnalyses, SceneImages, walk};
use isard_graphic_engine::renderer::graph::{Counted, Drawn, FRAME, Id, Layering, Listed, Part};
use isard_graphic_engine::renderer::pages::SourcePages;
use isard_graphic_engine::renderer::pages::slots::SlotDrawing;
use isard_graphic_engine::renderer::polar_caps::CapsOver;
use isard_graphic_engine::renderer::shadows::Shadows;
use isard_graphic_engine::renderer::view::{Clip, NO_CLIP};
use isard_map::camera::View;
use isard_map::camera::tiles::{ReliefTops, TileId};
use isard_map::ground::tiles::ground_view;
use isard_map::map::Map;
use isard_map::map::ground_draws::Step;
use isard_map::map::layer::{FrameScene, Layer};
use isard_map::map::masks::{
    data_masks_changed, draw_polygon_mask, hidden_masks, load_data_masks, polygon_masks_first, read_data_masks,
};
use isard_map::map::update::{FrameInputs, FrameLoading};
use isard_rhi::encode::Backend;
use isard_rhi::memory::{Gpu, Object};
use std::cell::Ref;
use std::rc::Rc;

/// When the host draws the next frame, as `ViewFrame::run` says
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Next {
    /// The map still loads: a frame now
    pub again: bool,
    /// A frame at this time (ms, the host's clock) though nothing changes; None if none
    pub wake_at: Option<f64>,
}

/// A frame of the map `host` shows
pub struct ViewFrame<'h, T: ViewHost> {
    /// The host of the map's view
    pub host: &'h mut T,
    /// What the host loads by itself still loads (`ViewHost::receive`)
    host_loading: bool,
    /// The relief's tiles round the viewshed's observers and the projectors, drawn into their depths
    /// (`MapView::observed_relief`)
    relief_around: Vec<TileId>,
    /// The labels are still being placed
    labels_settling: bool,
}

impl<'h, T: ViewHost> ViewFrame<'h, T> {
    /// The next frame of `host`, none of its steps run yet
    pub const fn new(host: &'h mut T) -> Self {
        Self {
            host,
            host_loading: false,
            relief_around: Vec::new(),
            labels_settling: false,
        }
    }
}

/// The frame, then its steps in their order
impl<T: ViewHost> ViewFrame<'_, T> {
    /// Runs the frame into `into`; when the next one is wanted
    ///
    /// # Errors
    ///
    /// What the GPU refused of the labels or of the draw, the purge done all the same
    pub fn run(&mut self, into: T::Into<'_>) -> Result<Next, String> {
        self.take_results();
        self.apply_changes();

        let wake_at = self.stream();

        self.upload();

        let drawn = self.place_labels().and_then(|()| self.draw(into));

        // What was freed is let go after the draw
        self.host.backend().memory().release();

        drawn.map(|again| Next { again, wake_at })
    }

    /// Takes the results of the tasks that finished: the tiles, the GPU's reads, the probes' answers
    pub fn take_results(&mut self) {
        self.host.begin_frame();

        let (now, layers_host) = (self.host.now(), self.layers_host());
        let (map_view, backend, _) = self.host.parts();

        if let Some(copy) = map_view.depth_copy.get_mut() {
            copy.poll(backend.memory());
        }

        let probed = map_view.poll_probe(backend.memory(), now);

        map_view.receive_tiles(now, &layers_host);
        // The probe's answer changed, or is still on its way back: the next frame reads it
        if probed {
            (map_view.redraw)();
        }
        self.host_loading = self.host.receive();
    }

    /// Applies the changes the map signalled: the frame counted, the flight and the controls under way, the camera
    /// following the relief
    pub fn apply_changes(&mut self) {
        let now = self.host.now();
        let (map_view, ..) = self.host.parts();

        map_view.layered.map.frame += 1;

        // The flight under way at the frame's time: a frame asked for while it goes on
        if map_view.layered.map.nav.advance_flight(now) {
            (self.host.map_view().redraw)();
        }
        self.host.play(now);

        // The controls that go on by themselves, then, after the probes' answers, the top round the eye as fresh as
        // it is
        let (map_view, backend, _) = self.host.parts();

        map_view.step_camera(backend.memory(), now);
        map_view.layered.map.nav.update_views();
        self.host.show_next_images();
    }

    /// Selects the tiles the camera's view wants, makes their requests and cancels those no longer wanted; the time (ms,
    /// the host's clock) a frame is needed though nothing changes (a request waiting for its turn, a retry), None if
    /// none
    fn stream(&mut self) -> Option<f64> {
        let now = self.host.now();
        let view = self.host.map_view().layered.map.nav.view.clone();

        self.host.place_things();

        let wake = self.stream_vector_tiles(&view, now);

        self.stream_layers(&view, now);

        wake
    }

    /// Uploads the tiles come from their tasks until the frame's budget ends, one at least, the others on the next
    /// frames (`docs/contribute/decisions.md`, "Budgets"): the vector tiles and the point clouds one after the other;
    /// then, within the same time, the layers holding a queue of their own (the relief, the raster layers, the 3D Tiles)
    pub fn upload(&mut self) {
        let layers_host = self.layers_host();
        let (map_view, backend, _) = self.host.parts();
        let gpu = backend.memory();

        map_view.layered.map.start_uploads(T::Raster::now());

        let until = map_view.layered.map.uploads_until;

        // The clock itself, read again after each tile: the frame's steps take their time from the host
        // (`ViewHost::now`)
        upload_until(until, T::Raster::now, || map_view.upload_next(gpu, &layers_host));

        let now = self.host.now();
        let (map_view, backend, _) = self.host.parts();

        map_view.upload_layers(backend.memory(), now);
    }

    /// Places the labels, under a time budget while the camera moves (`PLACE_STEP_MS`)
    fn place_labels(&mut self) -> Result<(), String> {
        let view = self.host.map_view().layered.map.nav.view.clone();

        self.place_labels_for(&view, Placing::Camera)
    }

    /// Draws the frame into `into`; whether the map still loads (another frame asked)
    fn draw(&mut self, into: T::Into<'_>) -> Result<bool, String> {
        let (view, size) = (self.host.map_view().layered.map.nav.view.clone(), self.host.size());
        let loading = self.draw_view(&view, size, into)?;
        let map_view = self.host.parts().0;

        map_view.frame_drawn();

        // What the probes read: a floor measured while tiles load is measured again once all are there
        map_view.layered.map.tiles_loading = loading;

        let after = after_draw(loading, map_view.probe.as_ref().is_none_or(ProbeQueue::floor_settled));

        if after.asks {
            (self.host.map_view().redraw)();
        }

        Ok(after.loading)
    }
}

/// Uploads one tile with `upload_next`, then others while some wait (what it gives back) and the clock `now` has not
/// reached `until` (ms): the tiles never stop coming, however late the frame
fn upload_until(until: f64, now: impl Fn() -> f64, mut upload_next: impl FnMut() -> bool) {
    while upload_next() && now() < until {}
}

/// What a frame drawn says of the map
#[derive(Debug, PartialEq)]
struct AfterDraw {
    /// It still loads (it is not idle)
    loading: bool,
    /// It asks for the next frame itself
    asks: bool,
}

/// What a frame drawn with tiles still `loading`, the floor under the center settled or not
/// (`ProbeQueue::floor_settled`: not while it is asked, on its way back, or measured while tiles loaded), says of the
/// map: loading until both are there, as the camera's height follows the floor. The frame asks for the next when the
/// floor alone is missing: while tiles load, those that arrive ask for theirs
const fn after_draw(loading: bool, floor_settled: bool) -> AfterDraw {
    AfterDraw {
        loading: loading || !floor_settled,
        asks: !floor_settled && !loading,
    }
}

impl<T: ViewHost> ViewFrame<'_, T> {
    /// The clock and the console a frame's step reports a failure with (`VectorTileLoading`)
    fn layers_host(&self) -> LayersHost<T::Raster> {
        LayersHost::new(self.host.map_view().redraw.clone())
    }

    /// Brings the vector tile layers' tiles to `view` at `now` (ms) (`VectorTileLoading::stream`); the time of the next
    /// frame needed though nothing changes
    pub fn stream_vector_tiles(&mut self, view: &View, now: f64) -> Option<f64> {
        let map = &mut self.host.parts().0.layered;
        let moving = map.map.nav.moving(now);

        map.vector_tiles.stream(
            &mut map.map.layers,
            (view, &map.map.nav.relief_tops),
            StreamAt {
                frame: map.map.frame,
                moving,
                now,
            },
        )
    }

    /// Brings the relief's tiles and the other layers' to `view` at `now` (ms), the relief's round the viewshed's
    /// observers and the projectors too (`MapView::stream_layers`)
    pub fn stream_layers(&mut self, view: &View, now: f64) {
        let (around, heights) = self.host.map_view().observed_relief(view, self.host.projectors());

        self.relief_around = around;
        self.host.parts().0.stream_layers(view, now, heights);
    }

    /// Places the labels for `view` as `placing` says (`MapView::place_labels`)
    ///
    /// # Errors
    ///
    /// An atlas the GPU does not take
    pub fn place_labels_for(&mut self, view: &View, placing: Placing) -> Result<(), String> {
        let now = self.host.now();
        let (map_view, backend, _) = self.host.parts();

        self.labels_settling = map_view.place_labels(backend.memory(), (view, now), placing)?;

        Ok(())
    }

    /// Takes in the tiles their tasks finished and what the host loads by itself: the part of the frame's first step an
    /// immersive session runs (it neither moves the camera nor reads what is under the cursor)
    pub fn receive_tiles(&mut self) {
        let (now, layers_host) = (self.host.now(), self.layers_host());

        self.host.parts().0.receive_tiles(now, &layers_host);
        self.host_loading = self.host.receive();
    }

    /// Draws `view` at `size` (device pixels) into `into`: the camera's view, or another's of the same frame (an eye of
    /// an immersive session), the frame's tiles selected and uploaded and its labels placed. In order: the
    /// frame's targets, the copy of the camera's depth and the backdrop are prepared; the layers' draws are listed;
    /// what reads the scene's depth is prepared (the shadows, the analyses, the images in the scene); the scene is
    /// drawn, then the next probe. Whether the map still loads
    ///
    /// # Errors
    ///
    /// A target, a module or a pipeline the backend does not make, an output it cannot draw into
    pub fn draw_view(&mut self, view: &View, size: (u32, u32), into: T::Into<'_>) -> Result<bool, String> {
        let canvas = self.host.begin_view(size, &into);
        let (now, reads) = (self.host.now(), self.host.reads());
        let moving = self.host.parts().0.layered.map.nav.moving(now);

        // The vector tiles left past the frame's upload step (`upload`), or left to ask after it: a
        // frame asked for them, as a host draws a frame only when asked
        let layered = &self.host.map_view().layered;
        let tiles_waiting = layered.vector_tiles.waiting() || layered.vector_tiles.needs_update(&layered.map.layers);

        if tiles_waiting {
            (self.host.map_view().redraw)();
        }

        let (map_view, backend, _) = self.host.parts();
        let gpu = backend.memory();

        map_view.set_sun_view(view);
        map_view.prepare_targets(gpu, size, (reads.depth, reads.ids))?;
        self.host.targets_prepared();

        // The camera's depth copied when due; the camera may stop before the next copy: a frame asked for then, by
        // every frame of a move, as a host may keep only the earliest wake
        let (map_view, backend, _) = self.host.parts();
        let gpu = backend.memory();
        let copy_wake = map_view.prepare_depth_copy(gpu, canvas, view, (now, moving));
        // The sky and the globe base, under everything; both lie as deep as the lowest ground under relief (a canyon
        // at the horizon shows the halo beyond, not the base)
        let depth = backdrop::depth(view, map_view.layered.map.terrain.as_ref().map(|(_, e)| *e));

        map_view.backdrop.prepare(gpu, view, depth);
        if let Some(at) = copy_wake {
            self.host.wake_at(at);
        }

        let frame = HostFrame {
            view,
            now,
            moving,
            canvas,
            effect_ids: reads.ids,
            float_targets: reads.float_targets,
        };
        let (map_view, backend, mut own) = self.host.parts();
        let updated = map_view.update(backend.memory(), &frame, &self.relief_around, &mut own);

        drop(own);
        map_view.upload_ground(backend.memory());

        // What loads may wait for the camera to rest: a frame asked for then, as a host draws a frame only when asked,
        // and only while something loads
        let rests = map_view.layered.map.nav.moving_until();

        if moving && updated.loading {
            self.host.wake_at(rests);
        }

        let (map_view, backend, _) = self.host.parts();
        let gpu = backend.memory();

        if map_view.relief_arrived() {
            (map_view.redraw)();
        }
        map_view.prepare_shadows(gpu, view, size);
        // What reads the camera's depth of the solid scene
        map_view.prepare_viewshed(gpu, (view, size), now);
        self.host.prepare_images(view, size)?;

        let (map_view, backend, _) = self.host.parts();

        map_view.prepare_sights(backend.memory(), (view, size), now);
        self.draw_scene(view, &updated.steps, now, into)?;

        // The next probe the camera or the host asked for, drawn after the frame
        let loading = updated.loading || tiles_waiting || self.host_loading || self.host.still_loads();
        let (map_view, backend, _) = self.host.parts();

        map_view.run_probe(backend, (now, loading))?;
        self.host.view_drawn(view);

        // A host waiting for a still picture (a screenshot) waits for its labels too
        let labels_settling = self.labels_settling || updated.labels_fading;

        Ok(loading || (labels_settling && self.host.waits_for_labels()))
    }

    /// Draws the scene of the frame seen from `view` into `into`, from the update's `steps` at `now` (ms): the
    /// layers' computations dispatched (the splats' sort and projection), the scene assembled and walked from its
    /// graph (`isard_graphic_engine::renderer::frame::walk`) after what the raster layers draw into their pools'
    /// pages, then drawn by the host with its own parts. With a layer drawing into a texture of its own, what it
    /// reads (the scene's depth) is sent first: the nodes before the copy of the camera's depth; the host then
    /// draws those layers, and the rest of the frame follows
    fn draw_scene(&self, view: &View, steps: &[Step], now: f64, into: T::Into<'_>) -> Result<(), String> {
        let host = &*self.host;
        let map_view = host.map_view();
        let projecting = host.projectors().next().is_some();
        let parts = map_view.frame_parts(steps, view, projecting, |layer| host.own_passes(layer));
        let images = host.scene_images(parts.observed_relief.as_ref());
        let scene = map_view.scene(&parts, view, images);
        let slot_drawings = map_view.layered.slot_drawings();
        let mut nodes = page_nodes(&slot_drawings, view);

        nodes.extend(walk(&scene, &map_view.targets));

        let sent = self.draw_before_frame(view, &scene.clip, &nodes)?;

        host.draw(
            &FrameNodes {
                nodes: &nodes[sent..],
                layers: &scene.layers,
                view,
                worlds: &parts.worlds,
                now,
            },
            into,
        )
    }

    /// Draws what the frame's pass reads and the host cannot draw within it: the layers' dispatches, then, with a
    /// layer drawing into a texture of its own, the `nodes` before the copy of the camera's depth and those layers.
    /// How many of `nodes` are drawn
    fn draw_before_frame(&self, view: &View, clip: &Clip, nodes: &[Drawn<'_, View>]) -> Result<usize, String> {
        let (host, backend) = (&*self.host, self.host.backend());
        let map_view = host.map_view();
        let mut renderer = map_view.renderer.borrow_mut();

        renderer.dispatch(backend, (view, clip), &map_view.layered.dispatches())?;

        if !map_view
            .layered
            .map
            .layers
            .iter()
            .any(|(_, layer)| layer.drawn_by_application())
        {
            return Ok(0);
        }

        let after = FRAME.iter().find(|node| node.id == Id::DepthCopy).map(|node| node.name);
        let sent = nodes
            .iter()
            .position(|node| node.target.is_none() || node.parts.iter().any(|part| Some(part.node) == after))
            .unwrap_or(nodes.len());

        renderer.draw_off_frame(backend, &nodes[..sent])?;
        // The host draws with the renderer free
        drop(renderer);
        host.draw_page_layers(view);

        Ok(sent)
    }
}

/// What a frame's update gives back
pub struct Updated {
    /// The steps to draw, in the layers' order
    pub steps: Vec<Step>,
    /// Tiles still load
    pub loading: bool,
    /// Labels still fade: a frame was asked for, the map not loading for it
    pub labels_fading: bool,
}

/// What the frame's steps do to the map, in their order
impl<B: Backend, H: RasterHost> MapView<B, H> {
    /// Takes in the tiles their tasks finished, at `now` (ms): the vector tiles', the relief's, then each layer's (a
    /// layer hidden meanwhile keeps them)
    pub fn receive_tiles(&mut self, now: f64, host: &LayersHost<H>) {
        let map = &mut self.layered.map;

        self.layered.vector_tiles.take_results(&mut map.layers, now, host);
        if let Some((terrain, _)) = &mut map.terrain {
            terrain.take_results(now);
        }
        for (_, layer) in map.layers.all_mut() {
            layer.take_results(now);
        }
    }

    /// Moves the camera before a frame, at `now` (ms): the controls that go on by themselves (the wheel's eased zoom,
    /// the inertia, the street-level flight), a frame asked for while one goes on; then the camera follows
    /// what was drawn (`isard_map::map::follow_camera`: the relief's tops made again as the relief changes, its center
    /// down to the ground, its eye kept clear), asking the probes
    pub fn step_camera(&mut self, gpu: &dyn Gpu, now: f64) {
        let map = &mut self.layered.map;
        let relief = isard_map::ground::relief_ground(&map.terrain);
        let mut probes = CameraProbes {
            depth: (&self.depth_copy, gpu, self.pixel_ratio),
            probe: Some(&mut self.probe),
            now,
            redraw: &*self.redraw,
            carries_ground: map.layers.iter().any(|(_, layer)| layer.carries_ground()),
            tiles_loading: map.tiles_loading,
        };

        if map.nav.step_controls((&relief, &probes), now) {
            (self.redraw)();
        }
        isard_map::map::follow_camera(&mut map.nav, &map.terrain, &mut probes);
    }

    /// Selects, at `now` (ms), the relief's tiles and the layers' that `view` wants, `heights` (the relief's round a
    /// viewshed's observers and the projectors) and the masks of data loaded off the view too
    pub fn stream_layers(&mut self, view: &View, now: f64, heights: Vec<TileId>) {
        let map = &mut self.layered.map;

        if let Some((terrain, _)) = &mut map.terrain {
            terrain.set_around(heights);
        }
        load_data_masks(&mut map.layers);
        each_loading(map, now, |layer, loading| layer.stream(view, loading));
    }

    /// Uploads the next thing waiting for the GPU within the frame's budget of time: a vector tile, else a point
    /// cloud's node. False once nothing waits
    pub fn upload_next(&mut self, gpu: &dyn Gpu, host: &LayersHost<H>) -> bool {
        let map = &mut self.layered;

        if map.vector_tiles.waiting() {
            let mut images = LabelImages {
                sprites: &mut map.sprites,
                atlases: &mut map.map.atlases,
            };

            if map
                .vector_tiles
                .upload_next(gpu, &mut map.map.layers, map.map.frame, &mut images, host)
            {
                return true;
            }
        }

        upload_next_node(&mut map.map.layers, gpu, map.map.frame)
    }

    /// Copies to the GPU, at `now` (ms), the tiles come to the relief and to the layers holding a queue of their own,
    /// each until the frame's time for its uploads ends (`Map::start_uploads`), one at least
    pub fn upload_layers(&mut self, gpu: &dyn Gpu, now: f64) {
        each_loading(&mut self.layered.map, now, |layer, loading| layer.upload(gpu, loading));
    }

    /// The frame's labels step for `view`, at `now` (ms): the glyphs and icons added since the last frame uploaded, the
    /// vector tiles' labels joined again when the tiles drawn changed (a failure is told and the frame drawn without
    /// them), then every layer's placed as `placing` says. Whether they are still being placed: a frame was asked for
    ///
    /// # Errors
    ///
    /// An atlas the GPU does not take
    pub fn place_labels(&mut self, gpu: &dyn Gpu, (view, now): (&View, f64), placing: Placing) -> Result<bool, String> {
        let map = &mut self.layered;

        map.map.atlases.upload(gpu)?;

        // The style layers' zoom ranges are judged by the map's zoom, not by their tiles'
        let zoom = map.map.nav.camera.zoom;

        if let Err(error) = map
            .vector_tiles
            .show_labels(gpu, &mut map.map.layers, LabelsAt { zoom, now })
        {
            H::warn(&format!("isard: the vector tiles' labels not shown: {error}"));
        }

        let settling = place_labels(&mut self.placement, &mut map.map, (view, now), placing);

        if settling {
            (self.redraw)();
        }

        Ok(settling)
    }

    /// Prepares the map's draws for the view `frame` describes, its targets prepared first: the relief (its tiles
    /// `around` the observers drawn too: `observed_relief`), the layers in their order (`own` preparing those the host
    /// draws itself), the raster layers' masks
    pub fn update(
        &mut self,
        gpu: &dyn Gpu,
        frame: &HostFrame<'_>,
        around: &[TileId],
        own: &mut impl OwnLayers<H>,
    ) -> Updated {
        let view = frame.view;
        let map = &mut self.layered;
        let (preload, relief_tops) = (map.map.nav.preload_view.clone(), map.map.nav.relief_tops.clone());
        let flight = preload
            .as_ref()
            .map(|(generation, destination)| (*generation, destination));
        let loading = map.map.frame_loading((frame.now, frame.moving), flight, &relief_tops);
        let inputs = FrameInputs {
            frame: &LayerFrame::of_view(gpu, view, frame.now),
            loading: &loading,
            fog: self.backdrop.atmosphere.map(|atmosphere| atmosphere.fog(view)),
        };

        map.map.nav.drawn = Some(view.clone());

        let mut preparation = LayerPreparation {
            host: frame,
            redraw: &self.redraw,
            pixel_ratio: self.pixel_ratio,
            inputs: &inputs,
            own,
            sun: self.sun_view.as_ref(),
            night: self.shadows.as_ref().map_or(0.0, Shadows::night),
            swipe: self.swipe.as_ref(),
            scene_depth: self.targets.depth_for_layers(),
            labels_fading: false,
        };
        let (steps, loading) = preparation.prepare_layers(&mut map.map, around);
        let labels_fading = preparation.labels_fading;

        // What the raster layers draw into the slots their tiles were just copied into, the hidden ones that mask
        // another too
        for (_, layer) in map.map.layers.all_mut() {
            if let Some(source) = as_raster_mut::<dyn Layer, H>(&mut **layer) {
                source.prepare_slots(gpu);
            }
        }

        Updated {
            steps,
            loading,
            labels_fading,
        }
    }

    /// After the frame is drawn, once for all its views: the tiles least recently drawn past the budgets given back, the
    /// images the raster layers and the relief copied into their pools closed, then the vector tiles' tasks started
    /// (after the draw, as Cesium sends its requests)
    pub fn frame_drawn(&mut self) {
        let map = &mut self.layered;

        map.map.keep_to_budgets();
        for (_, layer) in map.map.layers.all_mut() {
            if let Some(source) = as_raster_mut::<dyn Layer, H>(&mut **layer) {
                source.frame_drawn();
            }
        }
        if let Some((terrain, _)) = &mut map.map.terrain {
            terrain.frame_drawn();
        }
        map.vector_tiles.dispatch_tasks(&map.map.layers);
    }
}

/// Runs `step` on the relief, then on each layer shown from the bottom up and on the hidden masks, with what they read
/// of the frame at `now` (ms)
fn each_loading<H: RasterHost>(
    map: &mut Map<dyn Layer, ReliefLayer<H>>,
    now: f64,
    mut step: impl FnMut(&mut dyn Layer, &FrameLoading<'_>),
) {
    let moving = map.nav.moving(now);
    let loading = FrameLoading {
        flight: map
            .nav
            .preload_view
            .as_ref()
            .map(|(generation, view)| (*generation, view)),
        relief_tops: &map.nav.relief_tops,
        ..map.frame_loading((now, moving), None, ReliefTops::flat())
    };

    if let Some((terrain, _)) = &mut map.terrain {
        step(terrain, &loading);
    }
    for (_, layer) in map.layers.iter_mut() {
        step(layer, &loading);
    }
    for id in hidden_masks(&map.layers) {
        if let Some(layer) = map.layers.by_id_mut(id) {
            step(layer, &loading);
        }
    }
}

/// Places the labels of `map`'s layers for `view` at `now` (ms), from the top layer down: a label shows only where none
/// placed before it does. Whether a frame is wanted (a layer waits for what is placed, or the placement goes on over
/// the next frames)
fn place_labels<H: RasterHost>(
    placement: &mut Placement,
    map: &mut Map<dyn Layer, ReliefLayer<H>>,
    (view, now): (&View, f64),
    placing: Placing,
) -> bool {
    let moving = map.nav.moving(now);
    let relief = map
        .terrain
        .as_ref()
        .and_then(|(source, exaggeration)| isard_map::ground::frame_relief(source, *exaggeration));

    placement.place(
        &mut crate::labels::layer::symbol_layers_mut(&mut map.layers),
        (&map.nav.camera, view),
        relief,
        (now, moving),
        placing,
        // The clock itself, not the frame's time: it bounds the time the placement takes
        &H::now,
    )
}

/// What a view's layers are prepared with, the same for every host
struct LayerPreparation<'a, O> {
    host: &'a HostFrame<'a>,
    /// Asks the host for another frame
    redraw: &'a Rc<dyn Fn()>,
    /// Device pixels per CSS pixel
    pixel_ratio: f64,
    inputs: &'a FrameInputs<'a>,
    own: &'a mut O,
    sun: Option<&'a View>,
    /// How dark the night is (0 to 1: the layers' lights)
    night: f32,
    swipe: Option<&'a Swipe>,
    /// The solid scene's depth from the camera, as a layer binds it
    scene_depth: Option<Object>,
    labels_fading: bool,
}

impl<O> LayerPreparation<'_, O> {
    /// Prepares the relief and the layers of `map` in their order, from the bottom up. Consecutive raster layers shown in
    /// the same columns of the canvas are one draw of the ground over the relief; the relief is under everything, even
    /// when no raster draws it first, and is drawn round `around`'s tiles too (a viewshed's observers and the
    /// projectors). The steps to draw, and whether tiles are still loading
    fn prepare_layers<H: RasterHost>(
        &mut self,
        map: &mut Map<dyn Layer, ReliefLayer<H>>,
        around: &[TileId],
    ) -> (Vec<Step>, bool)
    where
        O: OwnLayers<H>,
    {
        let inputs = self.inputs;
        let columns = columns_shown(self.swipe, self.pixel_ratio);

        map.ground.begin_frame();

        let relief_loading = map
            .terrain
            .as_mut()
            .is_some_and(|(terrain, _)| terrain.update(inputs.frame, inputs.loading));
        // Taken out while they prepare: the rasters get the relief to drape on
        let mut layers = std::mem::take(&mut map.layers);
        let sources_loading = self.prepare_rasters::<H>(&mut layers, columns);

        read_data_masks(&mut layers);

        let mut walk = map.start_walk(&layers);

        walk.loading = relief_loading || sources_loading;

        // The layers that cut a raster layer with their polygons (a vector tile layer): their pages drawn first, off
        // the frame, these layers at the bottom of the stack and out of what follows
        let masks = polygon_masks_first(&mut layers);

        for index in 0..masks {
            draw_polygon_mask(map, &mut layers, index, inputs, columns, &mut walk);
            if let Some(layer) = layers.get_mut(index) {
                walk.loading |= self.prepare_layer(map, &mut **layer, None);
                walk.steps.push(Step::Layer(index));
            }
        }

        // The rasters cut by a mask of data and draped on a 3D layer: their pages cut before a layer reads them
        map.draw_cut_rasters(&mut layers, inputs, &mut walk);
        map.draw_first_ground(&layers, masks, inputs, columns, &mut walk);

        let mut index = masks;

        while index < layers.len() {
            if layers[index].1.ground_source().is_some() {
                index = map.draw_raster_run(&mut layers, index, inputs, columns, &mut walk);
                continue;
            }

            map.draw_layer_pages(&layers, index, inputs, columns, &mut walk);
            if let Some((layer, drape)) = map.layer_and_drape(&mut layers, index, &walk) {
                walk.loading |= self.prepare_layer(map, layer, drape);
                walk.steps.push(Step::Layer(index));
            }
            index += 1;
        }

        // A mask's tiles arrived in this frame, after the layers they cut read them: their pages in the next
        let masks_late = data_masks_changed(&layers);

        map.layers = layers;
        // Pages past the frame's budget (`draping`): composed in the next frames, the camera still or not
        if map.ground.pages_late() || masks_late {
            walk.loading = true;
            (self.redraw)();
        }
        map.draw_relief_around(inputs, around);
        if let Some((terrain, _)) = &map.terrain {
            terrain.finish();
        }

        (walk.steps, walk.loading)
    }

    /// Prepares the raster layers, on the ground or off it, before what draws them: their `columns` of the canvas, their
    /// polar caps; and the hidden masks, which no one draws. Whether tiles are still loading
    fn prepare_rasters<H: RasterHost>(
        &self,
        layers: &mut Layers<dyn Layer>,
        columns: impl Fn(u32) -> [f32; 2],
    ) -> bool {
        let inputs = self.inputs;
        let mut loading = false;

        for (id, layer) in layers.iter_mut() {
            if let Some(source) = layer.ground_source_mut() {
                source.set_columns(columns(id));
                if let Some(raster) = as_raster_mut::<dyn Layer, H>(&mut **layer) {
                    raster.prepare_caps(inputs.frame.gpu, inputs.frame.view, self.redraw);
                }
                loading |= layer.update(inputs.frame, inputs.loading);
            }
        }
        for id in hidden_masks(layers) {
            if let Some(layer) = layers.by_id_mut(id) {
                loading |= layer.update(inputs.frame, inputs.loading);
            }
        }

        loading
    }

    /// Prepares `layer` for the frame, `drape` the pages of the raster draped on it: its host's own by the host, the
    /// others by their `update`. Whether its content still loads
    fn prepare_layer<H: RasterHost>(
        &mut self,
        map: &Map<dyn Layer, ReliefLayer<H>>,
        layer: &mut (dyn Layer + 'static),
        drape: Option<SourcePages<'_>>,
    ) -> bool
    where
        O: OwnLayers<H>,
    {
        let view = self.inputs.frame.view;
        let loading = self.inputs.loading;
        let frame = crate::Frame {
            gpu: self.inputs.frame.gpu,
            camera: isard_map::camera::visible::layer_camera(&map.nav.camera, view),
            view,
            sun: self.sun,
            pixel_ratio: self.pixel_ratio,
            relief: map
                .terrain
                .as_ref()
                .and_then(|(source, exaggeration)| isard_map::ground::frame_relief(source, *exaggeration)),
            drape,
            night: self.night,
            canvas: self.host.canvas,
            effect_ids: self.host.effect_ids,
            now: self.host.now,
            float_targets: self.host.float_targets,
            images: FrameImages {
                icons: map.atlases.icons.bound(),
                glyphs: map.atlases.glyphs.bound(),
                scene_depth: self.scene_depth,
            },
        };
        let own = OwnUpdate { map, frame: &frame };

        if let Some(loads) = self.own.update(layer, &own) {
            return loads;
        }

        // A ground layer draws the ground's tiles again: those of the map's ground recorded so far
        if let Some(on_ground) = layer.as_any_mut().and_then(|layer| layer.downcast_mut::<GroundLayer>()) {
            let camera = &map.nav.camera;

            on_ground.prepare(
                &frame,
                &map.ground,
                &crate::relief::ground_layer::GroundCamera {
                    center: camera.center,
                    zoom: camera.zoom,
                    fog: self.inputs.fog,
                },
            );

            return false;
        }

        let again = layer.update(&frame, loading);

        // A symbol layer's labels fading: a frame asked for, the map not loading for it
        if again
            && layer
                .as_any()
                .is_some_and(<dyn std::any::Any>::is::<crate::labels::layer::SymbolLayer>)
        {
            (self.redraw)();
            self.labels_fading = true;

            return false;
        }

        again
    }
}

/// The columns of the canvas each layer shows in, by its id: its side of the `swipe`, else the whole canvas
fn columns_shown(swipe: Option<&Swipe>, pixel_ratio: f64) -> impl Fn(u32) -> [f32; 2] + Copy {
    move |id| {
        swipe
            .and_then(|swipe| swipe.columns(id, pixel_ratio))
            .unwrap_or(UNCLIPPED)
    }
}

/// What a step of the frame (`isard_map::map::ground_draws::Step`) lists in the scene
pub enum Listing<'a> {
    /// A layer its host draws itself, in its place among the layers: the host's part, numbered by the layer's index
    HostPart(Placeholder),
    /// A layer writing its own lists (`Layer::lists`), by its index
    Layer(usize),
    /// A draw of the ground (consecutive raster layers, or the relief alone), by its index, and its list seen from
    /// the frame's view
    Ground(usize, DrawList),
    /// A ground layer, by its index: the ground's tiles drawn again, from the map's ground and the layer's inputs
    OverGround(usize, OverGround<'a>),
}

/// What the scene of a frame borrows while it is assembled and drawn, kept by the host meanwhile
/// (`MapView::frame_parts`, then `MapView::scene`)
pub struct FrameParts<'a> {
    listings: Vec<Listing<'a>>,
    /// The copies of the world the view reaches besides itself (`View::copies`): the ground and the layers drawn
    /// again a world over
    pub worlds: Vec<View>,
    /// The relief round the observers (a viewshed's, the projectors'), as their depths draw it
    pub observed_relief: Option<DrawList>,
    caps: Vec<(&'a DrawList, CapsOver<'a>)>,
    depth_copy: Ref<'a, Option<DepthCopy<View>>>,
}

/// The scene of a view, assembled from what its layers prepared
impl<B: Backend, H: RasterHost> MapView<B, H> {
    /// What the scene of the frame drawn from `view` borrows, from the update's `steps`: what each step lists
    /// (`host_part` says of a layer the passes its host draws it in itself; None for a layer writing
    /// its lists), the copies of the world, the relief round the observers (a viewshed's, or the host's projectors
    /// when `projecting`), the raster layers' polar caps
    pub fn frame_parts(
        &self,
        steps: &[Step],
        view: &View,
        projecting: bool,
        host_part: impl Fn(&(dyn Layer + 'static)) -> Option<Passes>,
    ) -> FrameParts<'_> {
        let map = &self.layered;
        // The raster layers' polar caps over the globe's sphere, in the layers' order; none while it is not drawn
        let caps = if self.backdrop.draws.draws_sphere() {
            map.map
                .layers
                .iter()
                .filter_map(|(_, layer)| as_raster::<dyn Layer, H>(&**layer)?.caps())
                .map(|caps| (caps.drawn.list(), caps.drawn.over(self.backdrop.draws.globe_uniforms())))
                .collect()
        } else {
            Vec::new()
        };

        FrameParts {
            listings: map.listings(steps, view, host_part),
            worlds: view.copies().into_iter().map(|k| view.copy(k)).collect(),
            observed_relief: map.map.observed_relief(map.viewshed.wanted() || projecting),
            caps,
            depth_copy: self.depth_copy.borrow(),
        }
    }

    /// The scene of the frame drawn from `view`, for the renderer's walk
    /// (`isard_graphic_engine::renderer::frame::walk`): the backdrop, the polar caps, the ground's draws and the
    /// layers' lists in their order (each in its columns of the swipe), the shadows, the analyses, the copy of the
    /// camera's depth, the host's `images` in the scene
    #[must_use]
    pub fn scene<'a>(
        &'a self,
        parts: &'a FrameParts<'_>,
        view: &'a View,
        images: SceneImages<'a, View>,
    ) -> Scene<'a, View> {
        let map = &self.layered;
        // The polar caps are laid as the backdrop: once, counted to it
        let layers = parts
            .caps
            .iter()
            .map(|(list, over)| Listed {
                list,
                resources: over,
                layering: self.backdrop.draws.listed().layering,
            })
            .collect();
        let mut scene = Scene {
            view,
            backdrop: Some(self.backdrop.draws.listed()),
            layers,
            copies: &parts.worlds,
            shadows: self
                .shadows
                .as_ref()
                .zip(self.sun_view.as_ref())
                .map(|(shadows, sun)| shadows.drawn(sun)),
            analyses: map.analyses(),
            depth_copy: parts.depth_copy.as_ref().map(DepthCopy::listed),
            clip: map.clip_in(view),
            images,
        };

        map.write_lists(
            &parts.listings,
            |id| self.swipe.as_ref()?.columns(id, self.pixel_ratio),
            &mut scene,
        );

        scene
    }
}

impl<L: Layer + ?Sized, H: RasterHost> LayeredMap<L, H> {
    /// What each of the frame's `steps` lists, in their order, seen from `view`. `host_part` says of a layer
    /// the passes its host draws it in itself, None for a layer writing its lists
    pub fn listings(&self, steps: &[Step], view: &View, host_part: impl Fn(&L) -> Option<Passes>) -> Vec<Listing<'_>> {
        steps
            .iter()
            .filter_map(|step| match *step {
                Step::Rasters(draw) => Some(Listing::Ground(draw, self.map.ground.list(draw, &ground_view(view)))),
                Step::Layer(index) => {
                    let (_, layer) = self.map.layers.get(index)?;

                    if let Some(passes) = host_part(&**layer) {
                        return Some(Listing::HostPart(Placeholder::new(index as u32, passes)));
                    }

                    let on_ground = layer
                        .as_any()
                        .and_then(<dyn std::any::Any>::downcast_ref::<GroundLayer>);

                    Some(on_ground.map_or(Listing::Layer(index), |on_ground| {
                        Listing::OverGround(index, on_ground.draws.over(&self.map.ground))
                    }))
                }
            })
            .collect()
    }

    /// Writes the lists of `listings` into `scene.layers`, in their order: a host's part, a draw of the ground after
    /// its pages composed off the frame, or what a layer writes itself. Each layer is laid as its state says (on the
    /// copies of the world, above the shadows) in the columns of the canvas `columns` gives for its id (its side of a
    /// swipe; None: the whole canvas)
    pub fn write_lists<'a>(
        &'a self,
        listings: &'a [Listing<'a>],
        columns: impl Fn(u32) -> Option<[f32; 2]>,
        scene: &mut FrameScene<'a>,
    ) {
        let layers = &self.map.layers;
        let ground = &self.map.ground;
        let layering = |id: u32, layer: &L| Layering {
            repeats: layer.repeats_on_world_copies(),
            above_shadows: layer.above_shadows(),
            columns: columns(id),
            counted: Counted::Layer(id),
        };

        for listing in listings {
            match listing {
                Listing::HostPart(placeholder) => {
                    let Some((id, layer)) = placeholder.backend().and_then(|index| layers.get(index as usize)) else {
                        continue;
                    };

                    scene.layers.push(Listed {
                        list: &placeholder.list,
                        resources: placeholder,
                        layering: layering(*id, layer),
                    });
                }
                Listing::Ground(draw, list) => {
                    scene
                        .layers
                        .extend(ground.compositions(*draw).into_iter().map(Listed::from));
                    scene.layers.push((list, ground as &dyn Resources).into());
                }
                Listing::Layer(index) => {
                    if let Some((id, layer)) = layers.get(*index) {
                        layer.lists(scene, layering(*id, layer));
                    }
                }
                Listing::OverGround(index, over) => {
                    if let (Some((id, layer)), Some(on_ground)) = (layers.get(*index), over.list()) {
                        scene.layers.push(Listed {
                            list: on_ground,
                            resources: over,
                            layering: layering(*id, layer),
                        });
                    }
                }
            }
        }
    }

    /// What the analyses draw in the frame: the viewshed's passes; the lines of sight's outlines, then the viewshed's
    /// cones'
    #[must_use]
    pub fn analyses(&self) -> SceneAnalyses<'_, View> {
        SceneAnalyses {
            observer_depths: self.viewshed.observer_depths(),
            comparisons: self.viewshed.comparisons(),
            outlines: [self.sights.lists(), self.viewshed.outlines()].concat(),
            tints: self.viewshed.tints(),
        }
    }

    /// What the raster layers draw into their pools' pages this frame, before anything reads them: their tiles of
    /// another grid and their masks, their polar caps (`isard_graphic_engine::renderer::pages::slots`), those of the
    /// hidden layers that mask another too; none on a frame without a tile arrived
    #[must_use]
    pub fn slot_drawings(&self) -> Vec<SlotDrawing<'_>> {
        self.map
            .layers
            .all()
            .filter_map(|(_, layer)| as_raster::<L, H>(&**layer))
            .flat_map(|source| {
                let caps = source.caps.as_ref().map(crate::xyz::caps::Caps::drawing);

                std::iter::once(source.slot_drawing()).chain(caps)
            })
            .filter(|slot_drawing| slot_drawing.jobs.stages().next().is_some())
            .collect()
    }

    /// The layers' computations of the frame, run before their draws (the 3D Tiles' splats sorted and projected)
    #[must_use]
    pub fn dispatches(&self) -> Vec<(&DispatchList, &dyn Dispatched)> {
        self.map
            .layers
            .iter()
            .filter_map(|(_, layer)| layer.dispatches())
            .collect()
    }
}

/// A node for each list `slot_drawings` draw into their pools' pages, off the frame, from `view`
#[must_use]
pub fn page_nodes<'a>(slot_drawings: &'a [SlotDrawing<'a>], view: &'a View) -> Vec<Drawn<'a, View>> {
    slot_drawings
        .iter()
        .flat_map(|slot_drawing| {
            slot_drawing.jobs.stages().filter_map(move |list| {
                Some(Drawn {
                    view,
                    off_camera: false,
                    clip: NO_CLIP,
                    target: Some(Resources::offscreen(slot_drawing, list)?),
                    parts: vec![Part {
                        node: "raster slots",
                        pass: Pass::Offscreen,
                        lists: vec![(list, slot_drawing as &dyn Resources).into()],
                        copies: &[],
                    }],
                })
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{AfterDraw, after_draw, upload_until};

    /// The tiles uploaded of `waiting`, the clock a millisecond further at each, with `budget` milliseconds
    fn uploaded(waiting: u32, budget: f64) -> u32 {
        let sent = std::cell::Cell::new(0);

        upload_until(
            budget,
            || f64::from(sent.get()),
            || {
                sent.set(sent.get() + 1);
                sent.get() < waiting
            },
        );

        sent.get()
    }

    #[test]
    fn a_frame_uploads_its_tiles_within_its_budget_and_one_at_least() {
        assert_eq!(uploaded(2, 8.0), 2, "both within the budget");
        assert_eq!(uploaded(20, 8.0), 8, "the others on the next frames");
        assert_eq!(uploaded(3, 0.0), 1, "a frame already late");
    }

    #[test]
    fn a_floor_not_settled_asks_for_a_frame_once_the_tiles_are_there() {
        let says = |loading, asks| AfterDraw { loading, asks };

        assert_eq!(
            after_draw(false, true),
            says(false, false),
            "all there: the map is idle"
        );
        assert_eq!(
            after_draw(true, true),
            says(true, false),
            "the tiles ask as they arrive"
        );
        assert_eq!(after_draw(true, false), says(true, false), "the tiles first");
        assert_eq!(after_draw(false, false), says(true, true), "the floor alone is missing");
    }
}
