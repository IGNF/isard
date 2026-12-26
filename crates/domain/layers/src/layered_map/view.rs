//! A map as a renderer shows it, the same for every host (the page's engine on wgpu, the native application on
//! Metal): the map with what its layers share, the renderer drawing its frames on the host's backend, and what a
//! frame keeps beside the layers from one frame to the next (the sky and the globe, the frame graph's targets, the
//! copy of the camera's depth, the labels' placement, the probes).
//!
//! The frame's steps written here are the ones both hosts run; a host keeps what is its own (the page's effects and
//! its own WebGPU layers, the application's window) and calls them in the renderer's order
//! (`isard_graphic_engine::renderer::frame::FrameSource`).

use super::LayeredMap;
use crate::backdrop::Backdrop;
use crate::labels::placing::Placement;
use crate::xyz::host::RasterHost;
use isard_analysis::visibility::probe::Probe;
use isard_graphic_engine::renderer::depth_copy::DepthCopy;
use isard_graphic_engine::renderer::frame::Targets;
use isard_graphic_engine::renderer::frame::nodes::Renderer;
use isard_map::camera::View;
use isard_map::map::layer::Layer;
use isard_rhi::encode::Backend;
use isard_rhi::memory::Image;
use std::cell::RefCell;

/// The map shown by a renderer on the backend `B`, its raster layers loaded through the host `H`
pub struct MapView<B: Backend, H: RasterHost> {
    /// The map and what its layers share: its camera, its layers, its relief, its budgets
    pub map: LayeredMap<dyn Layer, H>,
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
    pub probe: Option<Probe>,
    /// What the probes are drawn into, made with the first: the solid scene's depth packed in a color, and its depth
    pub probe_target: Option<(Image, Image)>,
}

impl<B: Backend, H: RasterHost> MapView<B, H> {
    /// `map` shown with `backdrop` behind it, nothing drawn yet
    #[must_use]
    pub fn new(map: LayeredMap<dyn Layer, H>, backdrop: Backdrop) -> Self {
        Self {
            map,
            renderer: RefCell::default(),
            backdrop,
            targets: Targets::default(),
            depth_copy: RefCell::default(),
            placement: Placement::default(),
            probe: None,
            probe_target: None,
        }
    }
}
