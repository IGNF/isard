//! A map's frame, the same on every host (the page's engine on wgpu, the native application on wgpu or Metal).
//!
//! `ViewFrame::run` is the frame, its steps one after the other in the decided order
//! (`docs/contribute/decisions.md`, "The frame"): the results of the tasks that finished, the changes, the tiles'
//! selection, their uploads within the frame's budget, the labels, the draw, then the purge. `ViewFrame::draw_view`
//! draws one view of it: the camera's, or each eye's of an immersive session, which runs the steps itself. What a host
//! alone knows is asked through `ViewHost`: where the frame goes, its clock and its wake-ups, the layers and the
//! effects it draws itself, the images it holds, the things it moves before a frame.

use super::host::LayersHost;
use super::view::{HostFrame, MapView, OwnLayers, page_nodes};
use crate::backdrop;
use crate::labels::placing::Placing;
use crate::vector_tiles::loading::StreamAt;
use crate::xyz::host::RasterHost;
use isard_analysis::visibility::probe::ProbeQueue;
use isard_analysis::visibility::viewshed::Reach;
use isard_graphic_engine::renderer::draw::{DrawList, Passes};
use isard_graphic_engine::renderer::frame::{SceneImages, walk};
use isard_graphic_engine::renderer::graph::{Drawn, FRAME, Id, Listed};
use isard_graphic_engine::renderer::view::Clip;
use isard_map::camera::View;
use isard_map::camera::tiles::TileId;
use isard_map::map::layer::Layer;
use isard_map::map::update::Step;
use isard_rhi::encode::Backend;

/// What the host itself reads of a frame's targets, besides what the map's layers and analyses read
#[derive(Clone, Copy, Default)]
pub struct HostReads {
    /// The camera's depth of the solid scene (an effect, an image thrown on the scene)
    pub depth: bool,
    /// The features' ids (an effect)
    pub ids: bool,
    /// The backend draws into float targets (the heat maps' accumulation)
    pub float_targets: bool,
}

/// The frame's nodes a host draws into its output, with what its own parts of the frame read
pub struct FrameNodes<'a, 'n> {
    /// The nodes left to draw, the frame's pass among them
    pub nodes: &'a [Drawn<'n, View>],
    /// The scene's lists in the walk's order (the host's effects number the layers by them)
    pub layers: &'a [Listed<'n>],
    /// The frame's view
    pub view: &'a View,
    /// The copies of the world the view reaches besides itself
    pub worlds: &'a [View],
    /// The frame's time (ms, the host's clock)
    pub now: f64,
}

/// The map's view a host shows: on its backend, its raster layers loaded through its platform
pub type HostedView<T> = MapView<<T as ViewHost>::Backend, <T as ViewHost>::Raster>;

/// The host of a map's view: what `ViewFrame` asks of it while it runs a frame. A host provides its view, its backend,
/// its clock and output, what it loads and shows by itself, and how its frame is drawn (the first group of methods);
/// what it does besides at a step of the frame is the second group, each with a body doing nothing. What is the same
/// for every host is not asked here: the callback asking for a frame and the pixel ratio are the view's
/// (`MapView::redraw`, `MapView::pixel_ratio`)
pub trait ViewHost {
    /// The backend the frame is drawn on
    type Backend: Backend;
    /// The host its raster layers load through
    type Raster: RasterHost;
    /// What a frame is drawn into (the canvas or an eye's texture, a window's layer or pixels read back)
    type Into<'a>;
    /// What prepares the layers the host draws itself (`()` without such layers)
    type Own<'a>: OwnLayers<Self::Raster>
    where
        Self: 'a;

    // What a host must provide

    /// The map's view
    fn map_view(&self) -> &HostedView<Self>;

    /// The backend
    fn backend(&self) -> &Self::Backend;

    /// The map's view to change, with what is read beside it meanwhile: the backend, and what prepares the host's own
    /// layers
    fn parts(&mut self) -> (&mut HostedView<Self>, &Self::Backend, Self::Own<'_>);

    /// The time of the frame's steps (ms, the host's clock, `RasterHost::now`'s): the clock itself, a little later at
    /// each step, or read once at the frame's start (`begin_frame`), as the host prefers
    fn now(&self) -> f64;

    /// The frame's size, in device pixels
    fn size(&self) -> (u32, u32);

    /// Makes the output ready for a view of `size` (device pixels) drawn into `into`; the canvas's size
    fn begin_view(&mut self, size: (u32, u32), into: &Self::Into<'_>) -> (u32, u32);

    /// What the host reads of the frame's targets
    fn reads(&self) -> HostReads;

    /// Asks for a frame at `at` (ms, the host's clock) though nothing changes by then: the camera's depth copied once
    /// the camera stopped, a loading waiting for it to rest, a vector tile's request waiting for its turn
    fn wake_at(&mut self, at: f64);

    /// Takes in what the host loads by itself for its layers; whether some of it still loads
    fn receive(&mut self) -> bool;

    /// Where the images thrown on the scene are thrown from, and how far
    fn projectors(&self) -> impl Iterator<Item = Reach>;

    /// Prepares the images in the scene for the frame seen from `view` on a canvas of `size` device pixels
    ///
    /// # Errors
    ///
    /// A target the backend does not make
    fn prepare_images(&mut self, view: &View, size: (u32, u32)) -> Result<(), String>;

    /// What the walk draws of the images in the scene, the relief round the projectors `observed_relief`
    fn scene_images<'a>(&'a self, observed_relief: Option<&'a DrawList>) -> SceneImages<'a, View>;

    /// Draws the frame's nodes into `into` with the map's renderer, the host's own parts and effects with them
    ///
    /// # Errors
    ///
    /// A module or a pipeline the backend does not make, an output it cannot draw into
    fn draw(&self, frame: &FrameNodes<'_, '_>, into: Self::Into<'_>) -> Result<(), String>;

    // What a host may add at a step of the frame: nothing by default

    /// Before the frame's first step: the host's clock read, what it feeds its map with
    fn begin_frame(&mut self) {}

    /// Steps what the host plays by itself at `now` (ms), before the camera moves: a frame asked for while it plays
    fn play(&mut self, _now: f64) {}

    /// Places the things the host chooses round the view (trees, lamps, furniture), before the tiles are selected
    fn place_things(&mut self) {}

    /// What the host shows from this frame on (a video's next image, a panorama), once the camera moved and before the
    /// tiles are selected: the relief is loaded round where the images are thrown from
    fn show_next_images(&mut self) {}

    /// The frame's targets are prepared (`MapView::targets`): what the host keeps of them for its own layers
    fn targets_prepared(&mut self) {}

    /// Whether what a frame uploads or places of the host's own is still on its way (a tile asked for, a style), asked
    /// once this frame's uploads are done: said before them, the last tile uploaded would leave the map loading, and
    /// no other frame would come to say the contrary
    fn still_loads(&self) -> bool {
        false
    }

    /// Whether labels still fading keep the map loading (a host waiting for a still picture)
    fn waits_for_labels(&self) -> bool {
        false
    }

    /// The passes the host draws `layer` in itself; None for a layer writing its lists
    fn own_passes(&self, _layer: &(dyn Layer + 'static)) -> Option<Passes> {
        None
    }

    /// Draws, before the frame's pass, the layers that draw into textures of their own (`Layer::drawn_by_application`),
    /// seen from `view`: what they read of the frame is already sent
    fn draw_page_layers(&self, _view: &View) {}

    /// After the view is drawn and its probe sent, seen from `view`: what the host draws after a frame (its picking
    /// passes), what it lets go of
    fn view_drawn(&mut self, _view: &View) {}
}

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

        if map_view.take_results(backend.memory(), now, &layers_host) {
            (self.host.map_view().redraw)();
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

        map_view.layered.map.upload(backend.memory(), now);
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
    /// observers and the projectors too (`Map::stream`)
    pub fn stream_layers(&mut self, view: &View, now: f64) {
        let (around, heights) = self.host.map_view().observed_relief(view, self.host.projectors());

        self.relief_around = around;
        self.host.parts().0.layered.map.stream(view, now, heights);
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
