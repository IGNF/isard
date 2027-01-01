//! The port through which a map's frame (`super::frame::ViewFrame`) asks its host what the host alone knows
//! (`ViewHost`), and how a host prepares the layers it draws itself (`OwnLayers`).

use super::view::MapView;
use crate::relief::layer::ReliefLayer;
use crate::xyz::host::RasterHost;
use isard_analysis::visibility::viewshed::Reach;
use isard_graphic_engine::renderer::draw::{DrawList, Passes};
use isard_graphic_engine::renderer::frame::SceneImages;
use isard_graphic_engine::renderer::graph::{Drawn, Listed};
use isard_map::camera::View;
use isard_map::map::Map;
use isard_map::map::layer::Layer;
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
