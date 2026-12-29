//! A map as a renderer shows it, the same for every host (the page's engine on wgpu, the native application on
//! Metal): the map with what its layers share, the renderer drawing its frames on the host's backend, and what a
//! frame keeps beside the layers from one frame to the next (the sky and the globe, the frame graph's targets, the
//! copy of the camera's depth, the labels' placement, the probes).
//!
//! The frame's steps written here are the ones every host runs; `super::frame::ViewFrame` calls them in the
//! renderer's order (`isard_graphic_engine::renderer::frame::FrameSource`), a host adding what is its own (the
//! page's effects and its own WebGPU layers, the application's window) through `super::frame::ViewHost`.

use super::frame_scene::{Listing, place_labels};
use super::host::LayersHost;
use super::{LayeredMap, Layers};
use crate::backdrop::Backdrop;
use crate::labels::placing::{Placement, Placing};
use crate::lidar::layer::{PointCloudLayer, upload_next_node};
use crate::relief::ground_layer::GroundLayer;
use crate::relief::layer::ReliefLayer;
use crate::vector_tiles::loading::labels::{LabelImages, LabelsAt};
use crate::xyz::host::RasterHost;
use crate::xyz::layer::{UNCLIPPED, as_raster, as_raster_mut};
use isard_analysis::visibility::probe::{CameraProbes, Look, ProbeQueue, ProbedGround, SIDE, Solid};
use isard_analysis::visibility::viewshed::{Reach, relief_tiles};
use isard_graphic_engine::renderer::depth_copy::{DepthCopy, Due};
use isard_graphic_engine::renderer::draw::{DrawList, Pass, Passes, Placeholder, Resources};
use isard_graphic_engine::renderer::encode::HostParts;
use isard_graphic_engine::renderer::frame::nodes::Renderer;
use isard_graphic_engine::renderer::frame::{FrameImages, LayerFrame, Scene, SceneImages, Targets, depth_node};
use isard_graphic_engine::renderer::graph::{Layering, Listed};
use isard_graphic_engine::renderer::pages::SourcePages;
use isard_graphic_engine::renderer::picking::{Block, Drawn};
use isard_graphic_engine::renderer::polar_caps::CapsOver;
use isard_graphic_engine::renderer::shadows::Shadows;
use isard_map::camera::tiles::TileId;
use isard_map::camera::{View, sunlight};
use isard_map::map::Map;
use isard_map::map::layer::{Layer, write_frame_list};
use isard_map::map::update::{FrameHooks, FrameInputs, Step};
use isard_rhi::encode::{Backend, Commands};
use isard_rhi::memory::{Gpu, Image, Object, TargetFormat};
use std::cell::{Ref, RefCell};
use std::rc::Rc;

/// The map shown by a renderer on the backend `B`, its raster layers loaded through the host `H`
pub struct MapView<B: Backend, H: RasterHost> {
    /// The map and what its layers share: its camera, its layers, its relief, its budgets
    pub layered: LayeredMap<dyn Layer, H>,
    /// Draws the frame's nodes on the backend, its pipelines kept from one frame to the next. Borrowed while a frame
    /// is drawn, when the host draws its own parts of the frame from the map (`HostParts`)
    pub renderer: RefCell<Renderer<B>>,
    /// Space behind the globe, the plane's sky, the globe's sphere and its caps
    pub backdrop: Backdrop,
    /// The frame graph's targets: the sun's map with a sun, the camera's depth for its readers
    pub targets: Targets,
    /// The copies of the camera's depth read back: what is under a screen point (the cursor, the camera's pivot and
    /// grab on the buildings as on the relief)
    pub depth_copy: RefCell<Option<DepthCopy<View>>>,
    /// The labels' placement, kept from frame to frame
    pub placement: Placement,
    /// What the map measures by drawing (the first surface on the camera's arm, the highest round its eye, what stands
    /// at a position), made on first use
    pub probe: Option<ProbeQueue>,
    /// What the probes are drawn into, made with the first: the solid scene's depth packed in a color, and its depth
    pub probe_target: Option<(Image, Image)>,
    /// The sun's shadows and the night, None without a sun
    pub shadows: Option<Shadows>,
    /// The sun's view of the frame being drawn, None without a sun
    pub sun_view: Option<View>,
    /// Layers shown on one side of a vertical line only, None for a map shown whole
    pub swipe: Option<Swipe>,
    /// Asks the host for another frame: the host's own, given when the view is made
    pub redraw: Rc<dyn Fn()>,
    /// Device pixels per CSS pixel: 1 until the host sets it, with its output's size
    pub pixel_ratio: f64,
}

/// A swipe: `layers` shown left of `x` (CSS pixels from the left of the canvas), or right of it when `right`, and
/// `others` on the other side only
pub struct Swipe {
    /// The line, in CSS pixels from the left of the canvas
    pub x: f64,
    /// `layers` are shown right of the line
    pub right: bool,
    /// The layers shown on the swipe's side
    pub layers: Vec<u32>,
    /// The layers shown on the other side
    pub others: Vec<u32>,
}

impl Swipe {
    /// The columns of the canvas layer `id` shows in if it is a layer of the swipe (device pixels from the left, at
    /// `pixel_ratio` device pixels per CSS pixel), None for the others
    #[must_use]
    pub fn columns(&self, id: u32, pixel_ratio: f64) -> Option<[f32; 2]> {
        let x = (self.x * pixel_ratio) as f32;
        let right = if self.layers.contains(&id) {
            self.right
        } else if self.others.contains(&id) {
            !self.right
        } else {
            return None;
        };

        Some(if right { [x, 1e9] } else { [-1e9, x] })
    }

    /// Whether layer `id` shows at `x` (CSS pixels from the left of the canvas)
    #[must_use]
    pub fn shows(&self, id: u32, x: f64) -> bool {
        self.columns(id, 1.0)
            .is_none_or(|[from, to]| (f64::from(from)..f64::from(to)).contains(&x))
    }
}

/// What a host gives the frame it asks its map to update, besides the map's own
pub struct HostFrame<'a> {
    /// The frame's view
    pub view: &'a View,
    /// The frame's time (ms, the host's clock)
    pub now: f64,
    /// The camera moved during the last frames
    pub moving: bool,
    /// The canvas's size, in device pixels
    pub canvas: (u32, u32),
    /// An effect of the host reads the features' ids this frame
    pub effect_ids: bool,
    /// The backend draws into float targets (the heat maps' accumulation)
    pub float_targets: bool,
    /// Whose view the labels are placed for: the camera's, or an eye's of an immersive session
    pub placing: Placing,
}

/// A layer the host draws itself, as the map's update hands it over to prepare: the map as it stands (its layers set
/// aside), the frame the other layers update in
pub struct OwnUpdate<'a, H: RasterHost> {
    /// The map as it stands, its layers set aside
    pub map: &'a Map<dyn Layer, ReliefLayer<H>>,
    /// The frame the other layers update in
    pub frame: &'a crate::Frame<'a>,
}

/// The port of a host drawing layers itself, outside the draw lists (the page's own WebGPU layers): the map's update
/// hands each layer over, and the renderer its place in the frame (`HostParts`). `()` is a host without such layers
pub trait OwnLayers<H: RasterHost> {
    /// Prepares `layer` for the frame when it is one the host draws itself: whether it still loads; None for a layer
    /// of the map, which updates itself
    fn update(&mut self, layer: &mut dyn Layer, own: &OwnUpdate<'_, H>) -> Option<bool>;
}

impl<H: RasterHost> OwnLayers<H> for () {
    fn update(&mut self, _layer: &mut dyn Layer, _own: &OwnUpdate<'_, H>) -> Option<bool> {
        None
    }
}

/// What a frame's update gives back
pub struct Updated {
    /// The steps to draw, in the layers' order
    pub steps: Vec<Step>,
    /// Tiles still load
    pub loading: bool,
    /// Labels are still being placed or fade: a frame was asked for, the map not loading for it. A host waiting for a
    /// still picture (a screenshot) waits for this too
    pub labels_settling: bool,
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

impl<B: Backend, H: RasterHost> MapView<B, H> {
    /// `layered` shown with `backdrop` behind it, nothing drawn yet
    #[must_use]
    pub fn new(layered: LayeredMap<dyn Layer, H>, backdrop: Backdrop, redraw: Rc<dyn Fn()>) -> Self {
        Self {
            layered,
            renderer: RefCell::default(),
            backdrop,
            targets: Targets::default(),
            depth_copy: RefCell::default(),
            placement: Placement::default(),
            probe: None,
            probe_target: None,
            shadows: None,
            sun_view: None,
            swipe: None,
            redraw,
            pixel_ratio: 1.0,
        }
    }
}

/// The frame's steps both hosts run, in the renderer's order (`isard_graphic_engine::renderer::frame::FrameSource`)
impl<B: Backend, H: RasterHost> MapView<B, H> {
    /// Takes in what came back since the last frame, at `now` (ms): the copy of the camera's depth and the probe read
    /// back, the vector tiles and the point clouds' nodes their tasks finished. Whether another frame is wanted: the
    /// probe's answer changed, or it is still on its way back (the next frame reads it)
    pub fn take_results(&mut self, gpu: &dyn Gpu, now: f64, host: &LayersHost<H>) -> bool {
        if let Some(copy) = self.depth_copy.get_mut() {
            copy.poll(gpu);
        }

        let probed = self.poll_probe(gpu, now);

        self.layered
            .vector_tiles
            .take_results(&mut self.layered.map.layers, now, host);
        crate::lidar::layer::receive_all(&mut self.layered.map.layers);

        probed
    }

    /// Reads the probe back once its pixels came, at `now` (ms). Whether another frame is wanted: its answer changed, or
    /// it is still on its way back (the next frame reads it)
    pub fn poll_probe(&mut self, gpu: &dyn Gpu, now: f64) -> bool {
        self.probe
            .as_mut()
            .is_some_and(|probe| probe.poll(gpu, now) || probe.pending())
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

    /// Before the frame is drawn, at `now` (ms): the glyphs and icons added since the last frame uploaded, the vector
    /// tiles' labels joined again when the tiles drawn changed. A failure to show the labels is told and the frame
    /// drawn without them
    ///
    /// # Errors
    ///
    /// An atlas the GPU does not take
    pub fn show_labels(&mut self, gpu: &dyn Gpu, now: f64) -> Result<(), String> {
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

        Ok(())
    }

    /// Copies the camera's depth this frame when a copy is due (the frame's targets prepared first): `canvas` in
    /// device pixels, the camera `moving` or not at `now` (ms). While it
    /// moves, when the host is to draw a frame though nothing changes by then (ms, `now`'s clock), as the camera may
    /// stop meanwhile; without the camera's depth, the last copy is forgotten
    pub fn prepare_depth_copy(
        &mut self,
        gpu: &dyn Gpu,
        canvas: (u32, u32),
        view: &View,
        (now, moving): (f64, bool),
    ) -> Option<f64> {
        let Some(depth) = self.targets.camera_depth() else {
            if let Some(copy) = self.depth_copy.get_mut() {
                copy.forget();
            }
            return None;
        };
        let copy = self.depth_copy.get_mut().get_or_insert_with(|| DepthCopy::new(gpu));

        match copy.prepare(gpu, (depth, canvas), (view, self.pixel_ratio), (now, moving)) {
            Ok(Due::Later(at)) => Some(at),
            // A copy's pipelines are made as it is first drawn, by the renderer, which reports what it cannot make
            Ok(Due::Copy | Due::No) | Err(_) => None,
        }
    }

    /// The relief round the viewshed's observers, the `projectors` throwing an image and along the lines of sight,
    /// loaded off the view too: its mesh's tiles and the elevation tiles they take their heights from; none on flat
    /// ground
    #[must_use]
    pub fn observed_relief(&self, view: &View, projectors: impl Iterator<Item = Reach>) -> (Vec<TileId>, Vec<TileId>) {
        let Some((terrain, _)) = &self.layered.map.terrain else {
            return (Vec::new(), Vec::new());
        };

        relief_tiles(
            self.layered
                .viewshed
                .reaches()
                .chain(projectors)
                .chain(self.layered.sights.reaches()),
            view.body.circumference(),
            terrain.options.max_z,
        )
    }

    /// Updates the map for the frame `frame` describes, its targets prepared first: the relief (the tiles
    /// `observed` loaded off the view too: `observed_relief`), the labels placed, the layers in their order (`own`
    /// preparing those the host draws itself), the raster layers' masks, all within the map's budgets
    pub fn update(
        &mut self,
        gpu: &dyn Gpu,
        frame: &HostFrame<'_>,
        (around, heights): (Vec<TileId>, Vec<TileId>),
        own: &mut impl OwnLayers<H>,
    ) -> Updated {
        let view = frame.view;
        let map = &mut self.layered;
        let (preload, relief_tops) = (map.map.nav.preload_view.clone(), map.map.nav.relief_tops.clone());
        let flight = preload
            .as_ref()
            .map(|(generation, destination)| (*generation, destination));
        let loading = map.map.frame_loading(frame.moving, flight, &relief_tops);
        let inputs = FrameInputs {
            frame: &LayerFrame::of_view(gpu, view, frame.now),
            loading: &loading,
        };

        map.map.nav.drawn = Some(view.clone());

        let mut hooks = Hooks {
            host: frame,
            redraw: &self.redraw,
            pixel_ratio: self.pixel_ratio,
            inputs: &inputs,
            own,
            placement: &mut self.placement,
            fog: self.backdrop.atmosphere.map(|atmosphere| atmosphere.fog(view)),
            sun: self.sun_view.as_ref(),
            night: self.shadows.as_ref().map_or(0.0, Shadows::night),
            swipe: self.swipe.as_ref(),
            scene_depth: self.targets.camera_depth(),
            labels_settling: false,
        };
        let (steps, loading) = map.map.update(&inputs, (&around, heights), &mut hooks);
        let labels_settling = hooks.labels_settling;

        // What the raster layers draw into the slots their tiles were just copied into
        for (_, layer) in map.map.layers.iter_mut() {
            if let Some(source) = as_raster_mut::<dyn Layer, H>(&mut **layer) {
                source.prepare_slots(gpu);
            }
        }
        // The tiles least recently drawn past the budgets given back
        map.map.keep_to_budgets();

        Updated {
            steps,
            loading,
            labels_settling,
        }
    }

    /// The sun's view of the frame seen from `view`, kept for the frame's update and draw; None without a sun
    pub fn set_sun_view(&mut self, view: &View) {
        self.sun_view = self
            .shadows
            .as_ref()
            .map(|shadows| sunlight::sun_view(view, &shadows.sun));
    }

    /// Writes the shadows' uniforms for the frame of `view` on a canvas of `canvas` device pixels, once the frame's
    /// targets hold the camera's depth and the sun's map; nothing without a sun
    pub fn prepare_shadows(&mut self, gpu: &dyn Gpu, view: &View, canvas: (u32, u32)) {
        let (Some(shadows), Some(sun), Some(depth), Some(sun_map)) = (
            &mut self.shadows,
            &self.sun_view,
            self.targets.camera_depth(),
            self.targets.sun_map(),
        ) else {
            return;
        };
        // The ground is the plane z = 0 where nothing was drawn
        let flat = self.layered.map.terrain.is_none() && view.globe.factor <= 0.0;

        shadows.prepare(gpu, &sunlight::shadow_frame(view, sun, canvas, flat), (depth, sun_map));
    }

    /// Prepares the frame graph's targets for a canvas of `size` device pixels: the sun's map with a sun; the camera's
    /// depth of the solid scene for its readers (the shadows, a viewshed, the layers hidden behind the buildings, what
    /// is under a screen point once something solid stands on the ground, and the host when `host_depth`); the
    /// features' ids when the host reads them (`ids`); the relief's ground alone for the fills' patterns over it
    ///
    /// # Errors
    ///
    /// A target the backend does not make
    pub fn prepare_targets(
        &mut self,
        gpu: &dyn Gpu,
        size: (u32, u32),
        (host_depth, ids): (bool, bool),
    ) -> Result<(), String> {
        let map = &self.layered.map;
        let sun = self.shadows.is_some();
        let depth = sun
            || host_depth
            || self.layered.viewshed.wanted()
            || map
                .layers
                .iter()
                .any(|(_, layer)| layer.wants_scene_depth() || layer.solid());

        self.targets.prepare(gpu, size, (sun, depth, ids))
    }

    /// Uploads the instances and the uniforms of the ground's draws of the frame; nothing without a draw
    pub fn upload_ground(&mut self, gpu: &dyn Gpu) {
        let ground = &mut self.layered.map.ground;

        if !ground.draws().is_empty() {
            ground.upload(gpu);
        }
    }

    /// Whether relief came in during this frame's update: one more frame is then wanted, as the camera followed the
    /// relief before this frame's uploads and the frame would stay drawn from the former altitude. By the relief's
    /// generation, not by the altitude under the center: a settle moves the center (`Camera::settle_elevation`), the
    /// ground there differs on a slope, and a frame asked on that difference asked the next forever
    #[must_use]
    pub fn relief_arrived(&self) -> bool {
        let map = &self.layered.map;

        map.terrain
            .as_ref()
            .is_some_and(|(source, _)| map.nav.relief_changed(source.generation()))
    }

    /// The viewshed's frame seen from `view` on a canvas of `size` device pixels, reading the
    /// camera's depth of the solid scene: each observer's eye stands on the relief as drawn under it, which the
    /// probes measure at `now` (ms), a frame asked for when a measure is due. Nothing without a viewshed
    pub fn prepare_viewshed(&mut self, gpu: &dyn Gpu, (view, size): (&View, (u32, u32)), now: f64) {
        let map = &mut self.layered;

        if !map.viewshed.wanted() {
            return;
        }

        let relief = isard_map::ground::relief_ground(&map.map.terrain);
        let terrain = map.map.terrain.is_some();
        let probe = self.probe.get_or_insert_with(Default::default);
        let mut measure_due = false;
        let ground = |lon, lat| {
            let (drawn, due) = probe.relief_drawn((lon, lat), (&relief, terrain), now);

            measure_due |= due;
            drawn
        };
        let exaggeration = map.map.terrain.as_ref().map(|(_, e)| f64::from(*e));
        let sea = |lon, lat| map.map.sea_level(lon, lat);

        map.viewshed.prepare(
            gpu,
            (view, size, self.pixel_ratio as f32),
            self.targets.camera_depth(),
            (ground, sea, exaggeration),
        );
        if let Some(error) = map.viewshed.refusal() {
            H::warn(&format!("isard: the viewshed not drawn: {error}"));
        }
        if measure_due {
            (self.redraw)();
        }
    }

    /// The frame's outlines of the lines of sight drawn, seen from `view` on a canvas of `size` device pixels,
    /// each line from the probes' last measure of it at `now` (ms); a frame is asked for when the probe's answer
    /// changed or is on its way back. Nothing without a line
    pub fn prepare_sights(&mut self, gpu: &dyn Gpu, (view, size): (&View, (u32, u32)), now: f64) {
        if self.layered.sights.lines().is_empty() {
            return;
        }
        if self.poll_probe(gpu, now) {
            (self.redraw)();
        }

        let map = &mut self.layered;
        let relief = isard_map::ground::relief_ground(&map.map.terrain);
        let probe = self.probe.get_or_insert_with(Default::default);
        let ground = ProbedGround {
            relief: &relief,
            terrain: map.map.terrain.is_some(),
            tiles_loading: map.map.tiles_loading,
        };

        map.sights
            .prepare(gpu, (view, size, self.pixel_ratio as f32), probe, (ground, now));
    }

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

    /// Draws the next probe asked for after the frame, at `now` (ms); none while one is on its way back, or before a
    /// first frame. The solid scene's depth as the probe sees it goes into the probes' target, a block round its
    /// middle read back through the GPU's memory. What of the scene it measures (`Look::solid`): the relief (round
    /// the probe alone for a ground asked for), the layers' solid surfaces, or for a floor only the layers carrying
    /// their own ground
    ///
    /// # Errors
    ///
    /// The probes' target, a module or a pipeline the backend does not make
    pub fn run_probe(&mut self, backend: &B, now: f64) -> Result<(), String> {
        let Some(view) = self.layered.map.nav.drawn.clone() else {
            return Ok(());
        };
        let map = &self.layered.map;
        let look = {
            let ground = isard_map::ground::relief_ground(&map.terrain);

            self.probe
                .as_mut()
                .and_then(|probe| probe.next((&view, map.nav.camera.center), &ground, now))
        };
        let Some(look) = look else {
            return Ok(());
        };
        let gpu = backend.memory();

        if self.probe_target.is_none() {
            self.probe_target = Some((
                gpu.target(TargetFormat::Packed, (SIDE, SIDE))?,
                gpu.target(TargetFormat::Depth, (SIDE, SIDE))?,
            ));
        }

        let Some((color, depth)) = &self.probe_target else {
            return Ok(());
        };
        let relief = (!matches!(look.solid, Solid::Floor | Solid::Layers) && map.terrain.is_some())
            .then(|| map.ground.relief_list(look.solid == Solid::Relief));
        // The relief, then each layer's list of the frame
        let mut seen = Scene::of(&look.view);

        seen.layers.extend(
            relief
                .as_ref()
                .map(|list| Listed::from((list, &map.ground as &dyn Resources))),
        );
        for (_, layer) in &map.layers {
            let measured = match look.solid {
                Solid::All | Solid::Layers => true,
                Solid::Floor => layer.carries_ground(),
                Solid::Relief => false,
            };

            if measured {
                write_frame_list(&**layer, &mut seen, Layering::PLAIN);
            }
        }

        // Asked before it is drawn: the commands drawing it copy it once done
        let read = gpu.read(color, Look::block());
        let node = depth_node(&look.view, (color, depth), seen.layers, "probe");

        self.renderer.get_mut().draw_off_frame(backend, &[node])?;
        if let Some(probe) = &mut self.probe {
            probe.sent(look, view, read);
        }

        Ok(())
    }

    /// The layers a point at `x` (CSS pixels from the left of the canvas) may be picked on, among `only` if given: those
    /// the swipe shows there; `only` as it is without a swipe
    #[must_use]
    pub fn shown_at(&self, x: f64, only: Option<Vec<u32>>) -> Option<Vec<u32>> {
        let Some(swipe) = &self.swipe else {
            return only;
        };
        let layers = self.layered.map.layers.iter().map(|(id, _)| *id);

        Some(
            layers
                .filter(|id| only.as_ref().is_none_or(|only| only.contains(id)) && swipe.shows(*id, x))
                .collect(),
        )
    }

    /// Draws the picking pass around the screen point `at` (CSS pixels) within `radius`, after a frame drawn from
    /// `view` and the `copies` of the world it reaches: the pickable layers (those of `only`, when given), each the
    /// list it draws in the frame or, for one its host draws itself, a placeholder `host` draws in its place, over the
    /// relief's depth (the hills hide what lies behind them), on a canvas of `canvas` device pixels at `pixel_ratio`
    /// device pixels per CSS pixel, each layer of the `swipe` on its side of the line (None: a view that is not the
    /// canvas's, a controller's ray). The pass drawn, its pixels on their way back; None with no layer to draw or a
    /// point off the canvas
    ///
    /// # Errors
    ///
    /// More layers than ordinals, a module or a pipeline the backend does not make
    pub fn draw_pick<'f, P>(
        &self,
        backend: &'f B,
        (view, copies): (&View, &[View]),
        ((x, y), radius, only): ((f64, f64), f64, Option<&[u32]>),
        (canvas, pixel_ratio): ((u32, u32), f64),
        swipe: Option<&Swipe>,
        host: &P,
    ) -> Result<Option<Drawn>, String>
    where
        P: for<'p> HostParts<<B::Commands<'f> as Commands<B::Pipelines>>::Pass<'p>>,
    {
        let map = &self.layered.map;
        let Some(pickable) = map.pick_layers(only) else {
            return Ok(None);
        };
        let size = (canvas.0 as i32, canvas.1 as i32);
        let cursor = ((x * pixel_ratio) as i32, (y * pixel_ratio) as i32);

        if !x.is_finite() || !y.is_finite() || cursor.0 < 0 || cursor.1 < 0 || cursor.0 >= size.0 || cursor.1 >= size.1
        {
            return Ok(None);
        }

        let block = Block::around(cursor, radius * pixel_ratio, size);
        let relief = map.terrain.is_some().then(|| map.ground.relief_list(false));
        let ground = relief.as_ref().map(|list| (list, &map.ground as &dyn Resources).into());
        // A layer its host draws itself has no list: a placeholder numbered by its place among the layers
        let own: Vec<Placeholder> = pickable
            .iter()
            .map(|&(_, index)| Placeholder::new(index as u32, Passes::NONE.with(Pass::Pick)))
            .collect();
        // One list a layer, in the pass's order: the one it draws in the frame, or its placeholder
        let mut picked = Scene::of(view);

        for (&(_, index), own) in pickable.iter().zip(&own) {
            let Some((id, layer)) = map.layers.get(index) else {
                continue;
            };
            let layering = Layering {
                repeats: layer.repeats_on_world_copies(),
                columns: swipe.and_then(|swipe| swipe.columns(*id, pixel_ratio)),
                ..Layering::PLAIN
            };

            if !write_frame_list(&**layer, &mut picked, layering) {
                picked.layers.push(Listed {
                    list: &own.list,
                    resources: own,
                    layering,
                });
            }
        }

        let read = self.renderer.borrow_mut().pick_with(
            backend,
            (view, copies, &self.layered.clip_in(view)),
            (ground, &picked.layers),
            (canvas, &block),
            host,
        )?;

        // Each layer's numbering of the frame whose buffers the pass drew: a tile loaded or dropped before the answer
        // shifts nothing
        Ok(Some(Drawn {
            layers: map.pick_numbering(&pickable),
            block,
            read,
        }))
    }

    /// After the frame is drawn: the images the raster layers and the relief copied into their pools closed, then the
    /// vector tiles' tasks started (after the draw, as Cesium sends its requests)
    pub fn frame_drawn(&mut self) {
        let map = &mut self.layered;

        for (_, layer) in map.map.layers.iter_mut() {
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

/// What the map's update asks while it goes (`isard_map::map::update::FrameHooks`), the same for every host: the
/// labels placed, each layer updated with the frame (the host's own handed to it), a raster layer's polar caps, the
/// columns of the swipe, the atmosphere's fog
struct Hooks<'a, O> {
    host: &'a HostFrame<'a>,
    /// Asks the host for another frame
    redraw: &'a Rc<dyn Fn()>,
    /// Device pixels per CSS pixel
    pixel_ratio: f64,
    inputs: &'a FrameInputs<'a>,
    own: &'a mut O,
    placement: &'a mut Placement,
    fog: Option<([f32; 3], [f32; 2])>,
    sun: Option<&'a View>,
    /// How dark the night is (0 to 1: the layers' lights)
    night: f32,
    swipe: Option<&'a Swipe>,
    /// The solid scene's depth from the camera, as a layer binds it
    scene_depth: Option<Object>,
    labels_settling: bool,
}

impl<H: RasterHost, O: OwnLayers<H>> FrameHooks<dyn Layer, ReliefLayer<H>> for Hooks<'_, O> {
    fn redraw(&self) {
        (self.redraw)();
    }

    fn place_labels(&mut self, map: &Map<dyn Layer, ReliefLayer<H>>, layers: &mut Layers<dyn Layer>) {
        if place_labels(self.placement, map, layers, self.inputs, self.host.placing) {
            (self.redraw)();
            self.labels_settling = true;
        }
    }

    fn prepare_layer(
        &mut self,
        map: &Map<dyn Layer, ReliefLayer<H>>,
        layer: &mut (dyn Layer + 'static),
        drape: Option<SourcePages<'_>>,
    ) -> bool {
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
                    fog: self.fog,
                },
            );

            return false;
        }

        // A point cloud's nodes are received and uploaded by the frame's own steps (`MapView::take_results`,
        // `MapView::upload_next`), not by its update
        if let Some(cloud) = layer
            .as_any_mut()
            .and_then(|layer| layer.downcast_mut::<PointCloudLayer>())
        {
            return cloud.prepare(&frame, &crate::lidar::layer::Loading::of(loading));
        }

        let again = layer.update(&frame, loading);

        // A symbol layer's labels fading: a frame asked for, the map not loading for it
        if again
            && layer
                .as_any()
                .is_some_and(<dyn std::any::Any>::is::<crate::labels::layer::SymbolLayer>)
        {
            (self.redraw)();
            self.labels_settling = true;

            return false;
        }

        again
    }

    fn prepare_source(&mut self, source: &mut (dyn Layer + 'static)) {
        if let Some(source) = as_raster_mut::<dyn Layer, H>(source) {
            source.prepare_caps(self.inputs.frame.gpu, self.inputs.frame.view, self.redraw);
        }
    }

    fn columns(&self, id: u32) -> [f32; 2] {
        self.swipe
            .and_then(|swipe| swipe.columns(id, self.pixel_ratio))
            .unwrap_or(UNCLIPPED)
    }

    fn fog(&self, _view: &View) -> Option<([f32; 3], [f32; 2])> {
        self.fog
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_swipe_shows_its_layers_on_one_side_of_the_line_and_the_others_on_the_other() {
        let swipe = |right| Swipe {
            x: 100.0,
            right,
            layers: vec![1],
            others: vec![2],
        };
        // Device pixels, two a CSS pixel
        let (left, right) = (Some([-1e9, 200.0]), Some([200.0, 1e9]));

        assert_eq!(
            (swipe(false).columns(1, 2.0), swipe(false).columns(2, 2.0)),
            (left, right)
        );
        assert_eq!(
            (swipe(true).columns(1, 2.0), swipe(true).columns(2, 2.0)),
            (right, left)
        );
        assert_eq!(swipe(true).columns(3, 2.0), None, "a layer the swipe does not name");
        // What a click finds: the line at 100 CSS pixels
        assert_eq!([1, 2, 3].map(|id| swipe(false).shows(id, 40.0)), [true, false, true]);
        assert_eq!([1, 2, 3].map(|id| swipe(false).shows(id, 160.0)), [false, true, true]);
    }
}
