//! A map as a renderer shows it, the same for every host (the page's engine on wgpu, the native application on
//! wgpu or Metal): the map with what its layers share, the renderer drawing its frames on the host's backend, and what
//! a frame keeps beside the layers from one frame to the next (the sky and the globe, the frame graph's targets, the
//! copy of the camera's depth, the labels' placement, the probes).
//!
//! Here its state, its settings and what a frame prepares beside the layers (the targets, the shadows, the analyses); the
//! frame itself, step by step, is in `super::frame`.

use super::LayeredMap;
use crate::backdrop::Backdrop;
use crate::labels::placing::Placement;
use crate::xyz::host::RasterHost;
use isard_analysis::visibility::probe::ProbeQueue;
use isard_analysis::visibility::viewshed::{Reach, relief_tiles};
use isard_graphic_engine::renderer::depth_copy::{DepthCopy, Due};
use isard_graphic_engine::renderer::frame::Targets;
use isard_graphic_engine::renderer::frame::nodes::Renderer;
use isard_graphic_engine::renderer::shadows::Shadows;
use isard_map::camera::tiles::TileId;
use isard_map::camera::{View, sunlight};
use isard_map::map::layer::Layer;
use isard_rhi::encode::Backend;
use isard_rhi::memory::{Gpu, Image};
use std::cell::RefCell;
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
    /// Where the layers tell what they could not load; nobody listening, it goes to the console
    pub failures: isard_map::map::failures::Failures,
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
            failures: isard_map::map::failures::Failures::default(),
            pixel_ratio: 1.0,
        }
    }
}

/// What a frame prepares beside the layers (`super::frame::ViewFrame::draw_view` calls these), and its probes
impl<B: Backend, H: RasterHost> MapView<B, H> {
    /// Reads the probe back once its pixels came, at `now` (ms). Whether another frame is wanted: its answer changed, or
    /// it is still on its way back (the next frame reads it)
    pub fn poll_probe(&mut self, gpu: &dyn Gpu, now: f64) -> bool {
        self.probe
            .as_mut()
            .is_some_and(|probe| probe.poll(gpu, now) || probe.pending())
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
    /// features' ids when the host reads them (`ids`); the relief's ground alone for the fills' patterns over it. What
    /// is under a screen point reads the depth in the frames that copy it alone (`prepare_depth_copy`): without
    /// another reader, the others keep the target and do not draw into it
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
        let zoom = map.nav.camera.zoom;
        let read = sun
            || host_depth
            || self.layered.viewshed.wanted()
            || map.layers.iter().any(|(_, layer)| layer.wants_scene_depth());
        let solid = map.layers.iter().any(|(_, layer)| layer.solid(zoom));

        self.targets.prepare(gpu, size, (sun, read || solid, ids))?;
        self.targets.read_camera_depth(read);

        Ok(())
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
        let ground = map.probed_ground(&relief);

        map.sights
            .prepare(gpu, (view, size, self.pixel_ratio as f32), probe, (ground, now));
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
