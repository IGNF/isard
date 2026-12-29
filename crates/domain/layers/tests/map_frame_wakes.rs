//! When a map's frame (`isard_layers::layered_map::frame::ViewFrame`) asks its host for another: at a time, though
//! nothing changes by then (`ViewHost::wake_at`), or at once (the view's `redraw`); and when it plays what the host
//! animates (`ViewHost::play`). The host here has no GPU: its memory numbers its objects and its frames are not drawn.

use isard_analysis::visibility::viewshed::Reach;
use isard_graphic_engine::renderer::draw::DrawList;
use isard_graphic_engine::renderer::frame::{LayerFrame, SceneImages, frame};
use isard_graphic_engine::renderer::graph::Layering;
use isard_graphic_engine::renderer::ground::{Grid, Ground, Look};
use isard_layers::backdrop::Backdrop;
use isard_layers::city::models::layer::HeldModels;
use isard_layers::city::models::{Animation, ModelLayer};
use isard_layers::layered_map::LayeredMap;
use isard_layers::layered_map::frame::{FrameNodes, HostReads, ViewFrame, ViewHost};
use isard_layers::layered_map::view::MapView;
use isard_layers::xyz::host::FetchFailure;
use isard_layers::xyz::layer::{RasterLayer, RasterOptions, UNCLIPPED};
use isard_layers::xyz::native::{Abort, Image, Native, TileLoader, Tiles};
use isard_map::camera::tiles::TileId;
use isard_map::camera::{Pose, View};
use isard_map::ground::kept::KeptAltitudes;
use isard_map::map::Map;
use isard_map::map::layer::FrameScene;
use isard_map::map::layer::Layer;
use isard_map::map::update::FrameLoading;
use isard_map::navigation::flight::{Easing, Flight};
use isard_rhi::encode::{Attachments, Backend, Commands, ComputePass, PassInto, Pipelines, RenderPass};
use isard_rhi::memory::{self, Buffer, Gpu, Group, Numbers};
use isard_rhi::pipeline::{Step, Vertices};
use isard_system::native::local::{LocalFuture, run_tasks};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// An application's relief: 100 m everywhere, its tiles there at once
struct Plateau;

impl Tiles for Plateau {
    fn image(&self, _: TileId, _: u32, _: &Abort) -> LocalFuture<Result<Image, FetchFailure>> {
        Box::pin(std::future::ready(Err(FetchFailure::Missing)))
    }

    fn heights(&self, _: TileId, _: &Abort) -> LocalFuture<Result<Vec<f32>, FetchFailure>> {
        Box::pin(std::future::ready(Ok(vec![100.0; 256 * 256])))
    }
}

/// A layer whose tiles are asked for once the camera rests: it loads until then
struct LoadsAtRest;

impl Layer for LoadsAtRest {
    fn lists<'a>(&'a self, _scene: &mut FrameScene<'a>, _layering: Layering) {}

    fn update(&mut self, _: &LayerFrame<'_, View, KeptAltitudes>, loading: &FrameLoading<'_>) -> bool {
        loading.moving
    }
}

/// A layer writing down the steps of the frame it is given
#[derive(Default)]
struct Steps(Rc<RefCell<Vec<&'static str>>>);

impl Layer for Steps {
    fn take_results(&mut self, _now: f64) {
        self.0.borrow_mut().push("results");
    }

    fn stream(&mut self, _view: &View, _loading: &FrameLoading<'_>) {
        self.0.borrow_mut().push("selection");
    }

    fn upload(&mut self, _gpu: &dyn Gpu, _loading: &FrameLoading<'_>) {
        self.0.borrow_mut().push("upload");
    }

    fn update(&mut self, _: &LayerFrame<'_, View, KeptAltitudes>, _: &FrameLoading<'_>) -> bool {
        self.0.borrow_mut().push("draws");
        false
    }

    fn lists<'a>(&'a self, _scene: &mut FrameScene<'a>, _layering: Layering) {
        self.0.borrow_mut().push("lists");
    }
}

/// The size of the canvas (device pixels)
const CANVAS: (u32, u32) = (800, 600);
/// Past the time the camera counts as moving after its last move (ms)
const STILL: f64 = 1000.0;

/// A backend that keeps its objects' numbers and refuses to draw
#[derive(Default)]
struct Undrawn(Numbers);

/// What it never makes: a pipeline, a frame's commands, their passes
enum Never {}

fn refused<T>() -> Result<T, String> {
    Err("nothing is drawn here".into())
}

impl Backend for Undrawn {
    type Pipelines = Self;
    type Commands<'f> = Never;
    type Output<'f> = ();

    fn memory(&self) -> &dyn Gpu {
        &self.0
    }

    fn pipelines(&self) -> &Self {
        self
    }

    fn size(&self) -> (u32, u32) {
        CANVAS
    }

    fn samples(&self) -> u32 {
        1
    }

    fn resize_frame(&mut self, _: (u32, u32)) {}

    fn frame_image(&self) -> memory::Image {
        unreachable!("no effect reads the frame")
    }

    fn commands(&self) -> Result<Never, String> {
        refused()
    }

    fn begin(&self, (): ()) -> Result<Option<Never>, String> {
        Ok(None)
    }

    fn submit(&self, commands: Never) -> Result<(), String> {
        match commands {}
    }
}

impl Pipelines for Undrawn {
    type Module = ();
    type Pipeline = ();
    type Kernel = ();

    fn module(&self, _: &str, _: &isard_rhi::reflect::Reflected, _: &[(&str, f64)]) -> Result<(), String> {
        refused()
    }

    fn pipeline(&self, (): &(), _: Vertices, _: Attachments<'_>, _: &Step) -> Result<(), String> {
        refused()
    }

    fn kernel(&self, (): &(), _: &str) -> Result<(), String> {
        refused()
    }
}

impl Commands<Undrawn> for Never {
    type Pass<'p> = Self;
    type Compute<'p> = Self;

    fn pass<R>(&mut self, _: &PassInto<'_>, _: impl FnOnce(&mut Self) -> R) -> Result<R, String> {
        match *self {}
    }

    fn frame_pass<R>(
        &mut self,
        _: Option<[f64; 4]>,
        _: Option<isard_rhi::encode::TimedPart>,
        _: impl FnOnce(&mut Self) -> R,
    ) -> Result<R, String> {
        match *self {}
    }

    fn frame_into(&mut self, _: &memory::Image) -> Result<(), String> {
        match *self {}
    }

    fn output_pass<R>(&mut self, _: impl FnOnce(&mut Self) -> R) -> Result<R, String> {
        match *self {}
    }

    fn compute<R>(&mut self, _: impl FnOnce(&mut Self) -> R) -> Result<R, String> {
        match *self {}
    }
}

impl ComputePass<Undrawn> for Never {
    fn set_kernel(&mut self, (): &()) {
        match *self {}
    }

    fn bind(&mut self, (): &(), _: u32, _: &Group<'_>) {
        match *self {}
    }

    fn dispatch(&mut self, _: [u32; 3]) {
        match *self {}
    }
}

impl RenderPass<Undrawn> for Never {
    fn set_pipeline(&mut self, (): &()) {
        match *self {}
    }

    fn bind(&mut self, (): &(), _: u32, _: &Group<'_>) {
        match *self {}
    }

    fn vertex_buffer(&mut self, _: u32, _: &Buffer, _: u64) {
        match *self {}
    }

    fn draw_indexed(&mut self, _: (&Buffer, bool), _: (u32, u32), _: (u32, u32)) {
        match *self {}
    }

    fn draw(&mut self, _: (u32, u32), _: u32) {
        match *self {}
    }

    fn stencil_reference(&mut self, _: u32) {
        match *self {}
    }

    fn clear_stencil(&mut self) -> Result<(), String> {
        match *self {}
    }

    fn scissor(&mut self, _: Option<[u32; 4]>) {
        match *self {}
    }
}

/// A host whose clock the test sets, writing down what its frames ask of it
struct TestHost {
    backend: Undrawn,
    map_view: MapView<Undrawn, Native>,
    now: f64,
    /// The times of the frames asked for during the last one
    wakes: Vec<f64>,
    /// The last frame asked for another at once
    redrawn: Rc<Cell<bool>>,
    /// The time and the camera of each call to play what the host animates
    played: Vec<(f64, Pose)>,
}

impl TestHost {
    /// A map over Paris, reading what is under the cursor at every frame
    fn new() -> Self {
        let backend = Undrawn::default();
        let grid = Rc::new(Grid::new(backend.memory()));
        let redrawn = Rc::new(Cell::new(false));
        let asked = redrawn.clone();
        let layered = LayeredMap {
            map: Map {
                ground: Ground::new(grid.clone()),
                ..Map::default()
            },
            ..LayeredMap::default()
        };
        let mut map_view = MapView::new(
            layered,
            Backdrop::new(backend.memory(), grid),
            Rc::new(move || asked.set(true)),
        );
        let camera = &mut map_view.layered.map.nav.camera;

        (camera.width, camera.height) = (f64::from(CANVAS.0), f64::from(CANVAS.1));

        Self {
            backend,
            map_view,
            now: 0.0,
            wakes: Vec::new(),
            redrawn,
            played: Vec::new(),
        }
    }

    /// Draws the frame of `now` (ms), and its times asked for
    fn frame_at(&mut self, now: f64) -> Vec<f64> {
        self.now = now;
        self.wakes.clear();
        self.redrawn.set(false);
        frame(&mut ViewFrame::new(self), ()).expect("a frame");

        self.wakes.clone()
    }

    fn move_camera(&mut self) {
        self.map_view.layered.map.nav.camera.center.x += 1e-6;
    }
}

impl ViewHost for TestHost {
    type Backend = Undrawn;
    type Raster = Native;
    type Into<'a> = ();
    type Own<'a> = ();

    fn map_view(&self) -> &MapView<Undrawn, Native> {
        &self.map_view
    }

    fn backend(&self) -> &Undrawn {
        &self.backend
    }

    fn parts(&mut self) -> (&mut MapView<Undrawn, Native>, &Undrawn, ()) {
        (&mut self.map_view, &self.backend, ())
    }

    fn now(&self) -> f64 {
        self.now
    }

    fn size(&self) -> (u32, u32) {
        CANVAS
    }

    fn play(&mut self, now: f64) {
        self.played.push((now, self.map_view.layered.map.nav.pose()));
    }

    fn begin_view(&mut self, size: (u32, u32), (): &()) -> (u32, u32) {
        size
    }

    fn reads(&self) -> HostReads {
        HostReads {
            depth: true,
            ..HostReads::default()
        }
    }

    fn wake_at(&mut self, at: f64) {
        self.wakes.push(at);
    }

    fn receive(&mut self) -> bool {
        false
    }

    fn projectors(&self) -> impl Iterator<Item = Reach> {
        std::iter::empty()
    }

    fn prepare_images(&mut self, _: &View, _: (u32, u32)) -> Result<(), String> {
        Ok(())
    }

    fn scene_images<'a>(&'a self, _: Option<&'a DrawList>) -> SceneImages<'a, View> {
        SceneImages::default()
    }

    fn draw(&self, _: &FrameNodes<'_, '_>, (): ()) -> Result<(), String> {
        Ok(())
    }
}

#[test]
fn every_frame_of_a_move_asks_for_the_frame_that_copies_the_view_it_stops_on() {
    let mut host = TestHost::new();

    host.frame_at(0.0);
    assert!(
        host.frame_at(STILL).is_empty(),
        "the camera still, the frame asks for none"
    );

    host.move_camera();

    let asked = host.frame_at(STILL + 10.0);

    assert_eq!(asked.len(), 1);
    // A frame drawn meanwhile for another reason asks for the same time again: its host may have kept that frame alone
    assert_eq!(host.frame_at(STILL + 80.0), asked);
    // The camera still by then: its view copied, nothing asked for any more
    assert!(
        host.frame_at(asked[0]).is_empty(),
        "the view copied, no frame asked for"
    );
}

#[test]
fn a_loading_waiting_for_the_camera_to_rest_gets_the_frame_that_finds_it_still() {
    let mut host = TestHost::new();

    host.map_view.layered.map.layers.add(Box::new(LoadsAtRest));
    host.frame_at(0.0);
    host.frame_at(STILL);
    host.move_camera();

    let asked = host.frame_at(STILL + 10.0);
    let rests = host.map_view.layered.map.nav.moving_until();

    assert!(asked.contains(&rests), "{asked:?}");
    assert!(
        host.frame_at(rests).is_empty(),
        "the camera still, nothing asked for any more"
    );
}

#[test]
fn a_layer_is_given_each_step_of_the_frame_once_in_its_order() {
    let mut host = TestHost::new();
    let layer = Steps::default();
    let steps = layer.0.clone();

    host.map_view.layered.map.layers.add(Box::new(layer));
    host.frame_at(0.0);

    assert_eq!(*steps.borrow(), ["results", "selection", "upload", "draws", "lists"]);
}

#[test]
fn what_the_host_animates_plays_once_a_frame_where_the_flight_has_brought_the_camera() {
    let mut host = TestHost::new();
    let nav = &mut host.map_view.layered.map.nav;
    let from = nav.pose();
    let to = Pose {
        zoom: from.zoom + 2.0,
        ..from
    };

    nav.fly(Flight::ease(
        from,
        to,
        0.0,
        100.0,
        Easing::Sampled(Box::new([0.0, 1.0])),
    ));
    for now in [50.0, 100.0, 150.0] {
        host.frame_at(now);
    }

    let played: Vec<(f64, f64)> = host
        .played
        .iter()
        .map(|(now, at)| (*now, at.zoom - from.zoom))
        .collect();

    assert_eq!(played, [(50.0, 1.0), (100.0, 2.0), (150.0, 2.0)]);
}

/// White tiles, there at once, counted as they are asked for
struct CountedTiles(Rc<Cell<usize>>);

impl Tiles for CountedTiles {
    fn image(&self, _: TileId, size: u32, _: &Abort) -> LocalFuture<Result<Image, FetchFailure>> {
        self.0.set(self.0.get() + 1);

        let image = Image::new(size, size, vec![255; (size * size * 4) as usize]).ok_or(FetchFailure::Missing);

        Box::pin(std::future::ready(image))
    }

    fn heights(&self, _: TileId, _: &Abort) -> LocalFuture<Result<Vec<f32>, FetchFailure>> {
        Box::pin(std::future::ready(Err(FetchFailure::Missing)))
    }
}

#[test]
fn a_raster_whose_answers_all_come_between_two_frames_asks_for_its_other_tiles() {
    let mut host = TestHost::new();
    let asked = Rc::new(Cell::new(0));
    let options = RasterOptions {
        url: String::new(),
        min_z: 0,
        max_z: 19,
        ground: true,
        relief: None,
        body: isard_geodesy::body::Body::EARTH,
        size: 256,
        loader: Some(TileLoader(Rc::new(CountedTiles(asked.clone())))),
        grid: None,
        cog: None,
        blank: Rc::from([]),
    };
    let look = Look {
        opacity: 1.0,
        saturation: 1.0,
        clip: UNCLIPPED,
    };
    let raster = RasterLayer::<Native>::new(&host.backend.0, options, look, host.map_view.redraw.clone());
    let map = &mut host.map_view.layered.map;

    map.layers.add(Box::new(raster));
    map.loading.raster_requests = 2;

    // Drawn only when asked, every request answered between two frames
    let mut frames = 0;

    host.redrawn.set(true);
    while host.redrawn.get() {
        host.frame_at(STILL + f64::from(frames) * 16.0);
        run_tasks();
        frames += 1;
        assert!(frames < 200, "frames asked for without end");
    }

    let loaded = asked.get();

    assert!(loaded > 2, "{loaded} tiles asked for, no more than at once");
    host.frame_at(STILL + f64::from(frames) * 16.0);
    run_tasks();
    assert_eq!(
        asked.get(),
        loaded,
        "a frame nobody asked for finds no tile left to ask"
    );
}

#[test]
fn a_frame_that_received_relief_asks_for_another_at_once_then_none() {
    let mut host = TestHost::new();

    isard_layers::relief::layer::set_terrain(
        &mut host.map_view.layered.map,
        &host.backend.0,
        Some(r#"{"loader": 0}"#),
        vec![TileLoader(Rc::new(Plateau))],
        Vec::new(),
        Rc::new(|| {}),
    )
    .expect("a relief read by the application");

    // The relief's tiles asked for by the first frames, received by the next
    let asked: Vec<bool> = (0..12)
        .map(|k| {
            host.frame_at(f64::from(k) * STILL);
            run_tasks();
            host.redrawn.get()
        })
        .collect();

    assert!(
        asked.contains(&true),
        "the camera follows the relief received at the next frame"
    );
    assert_eq!(asked.last(), Some(&false), "the relief all there, the map is still");
}

#[test]
fn the_map_s_time_asks_for_a_frame_where_a_layer_that_follows_it_changed() {
    let mut host = TestHost::new();
    let mut models = HeldModels::new(host.backend.memory(), ModelLayer::default());

    models.models.set_animation(Some(Animation {
        clip: String::new(),
        speed: 1.0,
        clock: true,
        since: 0.0,
    }));

    let layered = &mut host.map_view.layered;
    let id = layered.map.layers.add(Box::new(models));

    assert!(layered.set_time(10_000.0), "its clip moved to the new time");
    assert!(!layered.set_time(10_000.0), "the same time again moves nothing");

    let models: &HeldModels = layered.map.layers.layer_of(id).expect("the model layer");

    assert_eq!(models.models.pose(), Some(("", 10.0)));
    layered.map.layers.remove(id);
    assert!(!layered.set_time(20_000.0), "no layer follows it");
    assert_eq!(layered.map.time, 20_000.0, "kept for the layers added after");
}
