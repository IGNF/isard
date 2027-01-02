//! The application's map, on wgpu or on Metal: the map's view (`isard_layers::layered_map::view::MapView`), the backend
//! it is drawn on, and what the application adds to its frames (`ViewHost`): the basemap's buildings and labels, the
//! things placed, the model files, the images and the videos in the scene, the picking requests.
//!
//! - `layers`: the layers the application adds, and their styles
//! - `gestures`: the camera's moves the controls ask for
//! - `images`: the photos, panoramas and videos in the scene

use super::backend::NativeBackend;
use super::map::BACKGROUND;
use super::models::ModelFiles;
use super::placed::PlacedThings;
use super::vectors::VectorLayer;
use isard_analysis::visibility::viewshed::Reach;
use isard_graphic_engine::renderer::draw::DrawList;
use isard_graphic_engine::renderer::effects::Effects;
use isard_graphic_engine::renderer::frame::SceneImages;
use isard_graphic_engine::renderer::ground::{Grid, Ground};
use isard_graphic_engine::renderer::picking::{self, Drawn, Hit, Requests};
use isard_graphic_engine::renderer::shadows::{Shadows, Sun};
use isard_layers::backdrop::Backdrop;
use isard_layers::city::models::layer::HeldModels;
use isard_layers::imagery::layer::{PanoramaSet, SceneImage};
use isard_layers::layered_map::LayeredMap;
use isard_layers::layered_map::frame::ViewFrame;
use isard_layers::layered_map::view::MapView;
use isard_layers::layered_map::view_host::{FrameNodes, HostReads, ViewHost};
use isard_layers::xyz::native::{Image, Native};
use isard_map::camera::{Camera, Pose, View, sunlight};
use isard_map::map::Map;
use isard_map::navigation::Movement;
use isard_rhi::memory::Gpu;
use isard_system::native::local::run_tasks;
use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// A frame the window had nothing to draw into is asked for again after this long (ms), a frame at 60 Hz: at once, a
/// window hidden would keep the application busy
const SKIPPED_MS: f64 = 1000.0 / 60.0;

/// The map's ground (`isard_map::ground::relief_ground`) from a `NativeMap`'s fields: the camera's state (`map.nav`)
/// stays free to move by it
macro_rules! relief {
    ($map:expr) => {
        isard_map::ground::relief_ground(&$map.map_view.layered.map.terrain)
    };
}

/// What the camera asks of what was drawn (`isard_analysis::visibility::probe::CameraProbes`), borrowing only the fields it uses.
/// `probe`: `Some(&mut map.map_view.probe)` in a frame or a gesture, `None` for a question outside them, which reads the
/// depth copy alone
macro_rules! probes {
    ($map:expr, $probe:expr) => {
        isard_analysis::visibility::probe::CameraProbes {
            depth: (
                &$map.map_view.depth_copy,
                $map.backend.memory(),
                $map.map_view.pixel_ratio,
            ),
            probe: $probe,
            now: $map.now,
            redraw: &*$map.map_view.redraw,
            carries_ground: $map
                .map_view
                .layered
                .map
                .layers
                .iter()
                .any(|(_, slot)| slot.carries_ground()),
            tiles_loading: $map.map_view.layered.map.tiles_loading,
        }
    };
}

mod gestures;
mod images;
pub(super) mod layers;

/// The application's map on the backend `B`
pub struct NativeMap<B: NativeBackend> {
    /// What draws it
    pub backend: B,
    /// The map as the renderer shows it: its camera, its layers, the renderer, the sky, the frame graph's targets
    pub map_view: MapView<B, Native>,
    /// The images in the scene, thrown from a camera or laid on a quad. Open, as the panoramas and the effects are, to a
    /// host using the map without the application: the picture tests add theirs there
    pub scene_images: Vec<SceneImage>,
    /// The 360° photos shown around their viewpoint
    pub panoramas: Vec<PanoramaSet>,
    /// The effects drawn over the frame; the application adds none
    pub effects: Effects,
    /// Whether it was said that the effects are drawn without the features' ids
    told_effects_without_ids: Cell<bool>,
    /// Whether a frame counts as loading while its labels still fade: for a still picture (`--screenshot`)
    pub waits_for_labels: bool,
    /// The model layers' files on their way
    pub(super) models: ModelFiles,
    /// The grid the ground's tiles are drawn with, which a raster layer's polar caps share
    grid: Rc<Grid>,
    /// The basemap's buildings, labels and the things placed in its tiles, once the application opened them
    pub(super) buildings: Option<VectorLayer>,
    pub(super) labels: Option<VectorLayer>,
    pub(super) placed: Option<PlacedThings>,
    /// The panorama to show once the relief under it is known
    pub(super) panorama: Option<super::imagery::ShownPanorama>,
    /// The videos playing, each with its image's place in `scene_images`
    pub(super) videos: Vec<(usize, super::imagery::PlayedVideo)>,
    /// The depth the projectors see the scene with, in turn; made with the first
    projector_depth: Option<isard_rhi::memory::Image>,
    /// The frame's size (device pixels)
    size: (u32, u32),
    /// The frame's time (ms, the host's clock)
    now: f64,
    /// When the map was opened (ms, the host's clock): its videos start then
    opened: f64,
    /// The last frame was not drawn: the window had nothing to draw it into (hidden, resized meanwhile)
    skipped: Cell<bool>,
    /// When a frame is asked for though nothing moves (a retry due)
    wake_at: Option<Instant>,
    picks: Requests<Pick>,
}

/// A picking request: its pass drawn (none without a layer to draw, or off the frame: answered from the ground alone),
/// the ground's position under the point (Mercator), the layers looked in (all if none)
struct Pick {
    drawn: Option<Drawn>,
    ground: Option<glam::DVec2>,
    only: Option<Vec<u32>>,
}

/// The answer to a picking request
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PickAnswer {
    /// The feature there, if any
    pub hit: Option<Hit>,
    /// The ground's position there (longitude, latitude); none above the horizon
    pub lon_lat: Option<[f64; 2]>,
}

impl<B: NativeBackend> NativeMap<B> {
    /// The map on `backend` with nothing on it: no layer, no sun, no network. Its frames are `size` device pixels at
    /// `ratio` device pixels per CSS pixel; `redraw` asks for one
    pub fn new(backend: B, size: (u32, u32), ratio: f64, redraw: Rc<dyn Fn()>) -> Self {
        let gpu = backend.memory();
        let grid = Rc::new(Grid::new(gpu));
        let layered = LayeredMap {
            map: Map {
                ground: Ground::new(grid.clone()),
                ..Default::default()
            },
            ..LayeredMap::default()
        };
        let map_view = MapView::new(layered, Backdrop::new(gpu, grid.clone()), redraw);
        let effects = Effects::new(gpu);
        let mut map = Self {
            backend,
            map_view,
            scene_images: Vec::new(),
            panoramas: Vec::new(),
            effects,
            told_effects_without_ids: Cell::new(false),
            waits_for_labels: false,
            models: ModelFiles::default(),
            grid,
            buildings: None,
            labels: None,
            placed: None,
            panorama: None,
            videos: Vec::new(),
            projector_depth: None,
            size,
            now: 0.0,
            opened: isard_system::platform::now(),
            skipped: Cell::new(false),
            wake_at: None,
            picks: Requests::default(),
        };

        map.resize(size, ratio);
        map
    }

    /// The map without a window, its frames of `size` pixels, antialiased, read back (`read_frame`)
    ///
    /// # Errors
    ///
    /// No GPU this backend draws with
    pub fn headless(size: (u32, u32), ratio: f64) -> Result<Self, String> {
        Ok(Self::new(B::headless(size, true)?, size, ratio, Rc::new(|| {})))
    }

    /// The next frames at `size` device pixels, `ratio` device pixels per CSS pixel
    pub fn resize(&mut self, size: (u32, u32), ratio: f64) {
        (self.size, self.map_view.pixel_ratio) = (size, ratio);
        self.backend.resize(size);

        let camera = &mut self.map_view.layered.map.nav.camera;

        (camera.width, camera.height) = (
            (f64::from(size.0) / ratio).max(1.0),
            (f64::from(size.1) / ratio).max(1.0),
        );
    }

    /// Draws a frame into the window's `surface`, or without a window into the backend's target; whether something
    /// still loads
    ///
    /// # Errors
    ///
    /// When the backend refuses the frame
    pub fn draw_frame(&mut self, surface: Option<&B::Surface>) -> Result<bool, String> {
        let next = ViewFrame::new(self).run(surface)?;

        if let Some(due) = next.wake_at {
            ViewHost::wake_at(self, due);
        }
        // A window without a size asks for a frame once it has one
        if self.skipped.replace(false) && self.size.0 > 0 && self.size.1 > 0 {
            ViewHost::wake_at(self, isard_system::platform::now() + SKIPPED_MS);
        }
        self.backend.poll()?;

        Ok(next.again)
    }

    /// The last frame drawn without a window
    ///
    /// # Errors
    ///
    /// When no frame was drawn there
    pub fn read_frame(&self) -> Result<Image, String> {
        let pixels = self.backend.read_target()?;

        Image::new(self.size.0, self.size.1, pixels).ok_or_else(|| "a frame of another size read back".to_owned())
    }

    /// The backend's memory, where the layers put their buffers
    pub fn gpu(&self) -> &dyn Gpu {
        self.backend.memory()
    }

    /// The camera as set or moved
    pub fn camera_as_moved(&self) -> Camera {
        let mut camera = self.map_view.layered.map.nav.camera.clone();

        if let Some(asked) = self.map_view.layered.map.nav.asked() {
            (camera.pitch, camera.zoom) = (asked.pitch, asked.zoom);
        }

        camera
    }

    /// Device pixels per CSS pixel
    pub fn pixel_ratio(&self) -> f64 {
        self.map_view.pixel_ratio
    }

    /// The sun lighting the map and casting its shadows (or the night's), none for a map without a sun
    pub fn set_sun(&mut self, sun: Option<Sun>) {
        match (sun, &mut self.map_view.shadows) {
            (None, shadows) => *shadows = None,
            (Some(sun), Some(shadows)) => shadows.sun = sun,
            (Some(sun), None) => self.map_view.shadows = Some(Shadows::new(self.backend.memory(), sun)),
        }
        (self.map_view.redraw)();
    }

    /// Moves the camera to `pose` as `movement` says: at once, an ease or a flight
    pub fn move_to(&mut self, pose: Pose, movement: Movement) {
        let now = isard_system::platform::now();

        self.map_view.layered.map.nav.move_to(pose, movement, now);
        (self.map_view.redraw)();
    }

    /// The Mercator position on the ground under a screen point (CSS pixels)
    pub fn ground_mercator(&self, x: f64, y: f64) -> Option<glam::DVec2> {
        self.map_view
            .layered
            .map
            .nav
            .ground_mercator((&relief!(self), &probes!(self, None)), x, y)
    }

    /// When a frame is asked for though nothing moves, if it is
    pub const fn due(&self) -> Option<Instant> {
        self.wake_at
    }

    /// An answer came in from a thread: the tasks waiting for it go on, and a frame is asked for, in which the layers
    /// take what the threads finished
    pub fn answered(&self) {
        run_tasks();
        (self.map_view.redraw)();
    }

    /// The event loop woke at `now`: the frame due is asked for, then no longer awaited
    pub fn woken(&mut self, now: Instant) {
        if self.wake_at.is_some_and(|at| at <= now) {
            self.wake_at = None;
            (self.map_view.redraw)();
        }
    }

    /// Asks what is under a screen point (CSS pixels), or nearest to it within `radius` CSS pixels, among the layers
    /// `only` (all if none): the picking pass is drawn now from the last frame's view, its pixels read back later. The
    /// request's number (`take_pick`)
    pub fn request_pick(&mut self, (x, y): (f64, f64), radius: f64, only: Option<Vec<u32>>) -> u32 {
        let nav = &self.map_view.layered.map.nav;
        // The layers' buffers are the last frame's: drawn with its view, and on the copies of the world it reached
        let view = nav.drawn.clone().unwrap_or_else(|| nav.camera.view());
        let copies: Vec<View> = view.copies().into_iter().map(|copy| view.copy(copy)).collect();
        // A pass not drawn is told, the request then answered from the ground alone
        let drawn = self
            .map_view
            .draw_pick(
                &self.backend,
                (&view, &copies),
                ((x, y), radius, only.as_deref()),
                (self.size, self.map_view.pixel_ratio),
                self.map_view.swipe.as_ref(),
                &(),
            )
            .inspect_err(|e| isard_system::platform::warn(&format!("isard: the picking pass: {e}")))
            .ok()
            .flatten();
        let ground = self.ground_mercator(x, y);
        // The fills tested on the ground: those shown at the point
        let only = self.map_view.shown_at(x, only);

        self.picks.push(Pick { drawn, ground, only })
    }

    /// The answer to picking request `id` once the GPU has it (then forgotten); none while it is on its way, or for a
    /// request given up
    pub fn take_pick(&mut self, id: u32) -> Option<PickAnswer> {
        if let Err(error) = self.backend.poll() {
            isard_system::platform::warn(&format!("isard: the picking: {error}"));
        }

        let pick = self.picks.take(id)?;
        let Some(pixels) = picking::pixels(self.backend.memory(), pick.drawn.as_ref()) else {
            self.picks.put_back(id, pick);

            return None;
        };
        let pixels = pixels.unwrap_or_else(|error| {
            isard_system::platform::warn(&format!("isard: a pick not read back: {error}"));

            Vec::new()
        });
        let drawn = pick.drawn.as_ref().map(|drawn| (drawn, pixels.as_slice()));
        let map = &self.map_view.layered.map;

        Some(PickAnswer {
            // None on a layer removed since
            hit: map
                .picked(drawn, pick.ground, pick.only.as_deref())
                .filter(|hit| map.layers.contains(hit.layer)),
            lon_lat: pick.ground.map(|m| isard_geodesy::crs::lon_lat(m).to_array()),
        })
    }

    /// The flow layers' particles stepped at the frame's time (`isard_layers::fields::step`); whether one plays. A
    /// square of the street wind that failed is asked for again later
    fn advance_flows(&mut self) -> bool {
        let layered = &mut self.map_view.layered;
        let step = isard_layers::fields::step::advance(
            layered.map.layers.layers_as_any_mut().map(|(_, layer)| layer),
            &mut layered.street_wind_tasks,
            (self.backend.memory(), &layered.map.nav.camera, self.now),
        );

        for error in &step.errors {
            isard_system::platform::warn(&format!("isard: {error}"));
        }
        if let Some(due) = step.wake_at {
            ViewHost::wake_at(self, due);
        }

        step.again
    }
}

/// What the application adds to its map's frame (`isard_layers::layered_map::frame::ViewFrame` runs it)
impl<B: NativeBackend> ViewHost for NativeMap<B> {
    type Backend = B;
    type Raster = Native;
    /// The window's surface; none without a window
    type Into<'a> = Option<&'a B::Surface>;
    /// No layer is the application's own: each updates itself and writes its lists
    type Own<'a> = ();

    fn map_view(&self) -> &MapView<B, Native> {
        &self.map_view
    }

    fn backend(&self) -> &B {
        &self.backend
    }

    fn parts(&mut self) -> (&mut MapView<B, Native>, &B, ()) {
        (&mut self.map_view, &self.backend, ())
    }

    fn now(&self) -> f64 {
        self.now
    }

    fn size(&self) -> (u32, u32) {
        self.size
    }

    fn begin_frame(&mut self) {
        self.now = isard_system::platform::now();
        self.take_model_files();

        // Taken out while they are given the map they feed
        let (mut buildings, mut labels, mut placed) = (self.buildings.take(), self.labels.take(), self.placed.take());

        for layer in [&mut buildings, &mut labels].into_iter().flatten() {
            layer.update(self);
        }
        if let Some(placed) = &mut placed {
            placed.update(self);
        }
        (self.buildings, self.labels, self.placed) = (buildings, labels, placed);
    }

    fn play(&mut self, _now: f64) {
        // A video playing shows its next frame at the map's next one
        if self.advance_flows() || self.videos.iter().any(|(_, video)| video.plays()) {
            (self.map_view.redraw)();
        }
    }

    fn place_things(&mut self) {
        let (chosen, wake_at) = self
            .map_view
            .layered
            .choose_placed(isard_system::platform::now(), &isard_system::platform::warn);

        if let Some(at) = wake_at {
            ViewHost::wake_at(self, at);
        }
        for (id, instances) in chosen {
            if let Some(models) = self.layer_mut::<HeldModels>(id) {
                models.models.set_instances(instances);
            }
        }
    }

    fn show_next_images(&mut self) {
        self.play_videos();
        // Told once: it was taken out to be shown
        if let Err(error) = self.show_panorama() {
            eprintln!("isard-native: panorama: {error}");
        }
    }

    /// The size was given before the frame (`resize`)
    fn begin_view(&mut self, size: (u32, u32), _surface: &Self::Into<'_>) -> (u32, u32) {
        size
    }

    fn reads(&self) -> HostReads {
        HostReads {
            depth: self.effects.wants_depth()
                || self.panoramas.iter().any(PanoramaSet::shows)
                || self.scene_images.iter().any(SceneImage::throws),
            ids: self.effects.wants_ids(),
            float_targets: self.backend.float_targets(),
        }
    }

    fn wake_at(&mut self, at: f64) {
        let wait = (at - isard_system::platform::now()).max(0.0) / 1000.0;
        let at = Instant::now() + Duration::from_secs_f64(wait);

        self.wake_at = Some(self.wake_at.map_or(at, |sooner| sooner.min(at)));
    }

    /// Whether a model's file is still on its way
    fn receive(&mut self) -> bool {
        self.receive_models()
    }

    /// Whether the buildings or the labels are still on their way: their style, or their tiles
    fn still_loads(&self) -> bool {
        let layered = &self.map_view.layered;
        let tiles_load = layered.vector_tiles.loading(&layered.map.layers);

        [&self.buildings, &self.labels]
            .into_iter()
            .flatten()
            .any(|layer| layer.waits_for_its_style() || tiles_load)
    }

    fn waits_for_labels(&self) -> bool {
        self.waits_for_labels
    }

    fn projectors(&self) -> impl Iterator<Item = Reach> {
        self.scene_images
            .iter()
            .filter_map(SceneImage::observer)
            .map(Reach::from)
    }

    fn prepare_images(&mut self, view: &View, size: (u32, u32)) -> Result<(), String> {
        self.prepare_scene_images(view, size)
    }

    fn scene_images<'a>(&'a self, observed_relief: Option<&'a DrawList>) -> SceneImages<'a, View> {
        self.drawn_images(observed_relief)
    }

    fn draw(&self, frame: &FrameNodes<'_, '_>, surface: Option<&B::Surface>) -> Result<(), String> {
        let effects = self
            .map_view
            .effect_draws(&self.effects, &self.backend, frame, &self.told_effects_without_ids);
        let [r, g, b] = BACKGROUND.map(f64::from);
        let mut renderer = self.map_view.renderer.borrow_mut();

        let drawn = self
            .backend
            .draw_into(surface, self.map_view.pixel_ratio, |backend, output| {
                renderer.draw(backend, (frame.nodes, &effects), [r, g, b, 1.0], output)
            })?;

        self.skipped.set(!drawn);

        Ok(())
    }
}

/// The light of the application's map over `center` (`map::sun`) by day; at `night` the sun is under the horizon: no shadows, the
/// night's tint, the lights
pub(super) fn light(night: bool, center: [f64; 2]) -> Option<Sun> {
    let (azimuth, altitude, opacity, dusk) = if night {
        (f64::NAN, f64::NAN, 0.0, 1.0)
    } else {
        super::map::sun(center)
    };

    sunlight::sunlight(azimuth, altitude, opacity, dusk)
}
