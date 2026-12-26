//! The polar caps of a raster layer: past Web Mercator's last latitude (85.05°), where no tile reaches, each pole's
//! image an azimuthal view of the pole drawn from the layer's grid (longitudes and latitudes, a polar grid), laid on a
//! disc of the globe (`isard_graphic_engine::renderer::polar_caps`). The layer plans each pole from the layer's grid and fetches the
//! mosaic of its source images (`super::grid::Grid::cap`); the GPU draws the pole from it as it draws a
//! reprojected tile (`isard_graphic_engine::renderer::pages::slots::Job::Reproject`).
//! Asked for once the globe shows, kept in a target of two layers (the north, the south).

use super::grid::Grid;
use super::host::{Aborts, Mosaic, RasterHost};
use super::layer::RasterLayer;
use isard_graphic_engine::renderer::ground;
use isard_graphic_engine::renderer::pages::slots::{Job, MaskJobs, Masking};
use isard_graphic_engine::renderer::polar_caps::PolarCaps;
use isard_rhi::memory::{Gpu, TargetFormat};
use std::cell::RefCell;
use std::rc::Rc;

/// Pixels across a cap's image: some 1.1 km a pixel, finer than the globe shows it before it turns into the plane
pub const CAP_PX: u32 = 1024;

/// A pole's mosaic arrived, not drawn yet
type Inbox<H> = Rc<RefCell<Vec<(u32, Mosaic<<H as RasterHost>::Image>)>>>;

/// A raster layer's polar caps: their grid and source, their images, what arrived
pub struct Caps<H: RasterHost> {
    /// The layer's grid, which plans them
    grid: Rc<Grid<H>>,
    /// The layer's URL template, their source tiles'
    url: String,
    /// The poles' images, drawn by the GPU, and their draws over the globe
    pub drawn: PolarCaps,
    /// The poles drawn this frame from their mosaics, before the globe reads them
    jobs: MaskJobs,
    /// Both asked for (once the globe shows), and which are in the images
    asked: bool,
    ready: [bool; 2],
    abort: Option<H::Abort>,
    inbox: Inbox<H>,
    /// Copied this frame: closed once it is submitted (`release`)
    uploaded: Vec<Mosaic<H::Image>>,
}

impl<H: RasterHost> Caps<H> {
    /// The caps of a source at `url` in `grid`, drawn as instances of the ground's grid `tiles`, none asked for
    /// yet
    ///
    /// # Errors
    ///
    /// When the GPU makes no target of `CAP_PX` a side
    pub fn new(memory: &dyn Gpu, tiles: Rc<ground::Grid>, (grid, url): (Rc<Grid<H>>, String)) -> Result<Self, String> {
        let images = memory.target_layers(TargetFormat::Colors, (CAP_PX, CAP_PX), 2, false)?;

        Ok(Self {
            grid,
            url,
            drawn: PolarCaps::new(memory, tiles, images),
            jobs: MaskJobs::default(),
            asked: false,
            ready: [false; 2],
            abort: None,
            inbox: Rc::default(),
            uploaded: Vec::new(),
        })
    }

    /// Another URL (the layer's source changed): its caps asked for again, the old ones shown until they arrive
    pub fn set_url(&mut self, url: String) {
        if let Some(abort) = self.abort.take() {
            abort.abort();
        }
        self.inbox.borrow_mut().clear();
        self.url = url;
        self.asked = false;
    }

    /// Asks for both caps once the globe shows (`globe`: its factor), queues the drawing of those arrived, lists
    /// the poles there with the layer's `look` (its opacity, its saturation); `redraw` asked for as each arrives
    pub fn prepare(&mut self, memory: &dyn Gpu, globe: f64, look: (f32, f32), redraw: &Rc<dyn Fn()>) {
        if globe > 0.0 && !self.asked {
            self.request(redraw);
        }

        for (pole, mut mosaic) in self.inbox.borrow_mut().drain(..) {
            if let Ok(picture) = mosaic.picture(memory) {
                self.jobs.push(Job::Reproject {
                    slot: pole as u16,
                    mosaic: picture,
                    mesh: std::mem::take(&mut mosaic.mesh),
                });
                self.ready[pole as usize] = true;
            }
            self.uploaded.push(mosaic);
        }
        self.jobs.prepare(memory, CAP_PX);

        self.drawn.prepare(memory, look, self.ready);
    }

    /// Whether a pole's image is there
    #[must_use]
    pub fn shows(&self) -> bool {
        self.ready.contains(&true)
    }

    /// The poles to draw this frame, as the frame draws a pool's slots (`isard_graphic_engine::renderer::pages::slots`)
    #[must_use]
    pub fn drawing(&self) -> Masking<'_> {
        Masking {
            jobs: &self.jobs,
            pool: self.drawn.images(),
        }
    }

    /// Closes the images copied this frame, once it is submitted
    pub fn release(&mut self) {
        self.uploaded.clear();
    }

    /// Asks for both caps; one the source has nothing for, or that fails, stays the globe's color
    fn request(&mut self, redraw: &Rc<dyn Fn()>) {
        let Some(abort) = H::Abort::start() else {
            return;
        };

        self.asked = true;
        for pole in 0..2 {
            let (grid, url, abort, inbox, redraw) = (
                self.grid.clone(),
                self.url.clone(),
                abort.clone(),
                self.inbox.clone(),
                redraw.clone(),
            );

            H::spawn(async move {
                if let Ok(mosaic) = grid.cap(&url, pole == 0, CAP_PX, &abort).await
                    && !abort.aborted()
                {
                    inbox.borrow_mut().push((pole, mosaic));
                    redraw();
                }
            });
        }
        self.abort = Some(abort);
    }
}

impl<H: RasterHost> Drop for Caps<H> {
    fn drop(&mut self) {
        if let Some(abort) = self.abort.take() {
            abort.abort();
        }
        self.inbox.borrow_mut().clear();
        self.release();
    }
}

/// A raster layer with its polar caps: made with it, prepared before its tiles, let go with its images
impl<H: RasterHost> RasterLayer<H> {
    /// Its polar caps from its grid and URL, where its grid reaches past Web Mercator's tiles; else none, the globe's
    /// color there; drawn as instances of the ground's grid `tiles`
    pub fn set_caps(&mut self, memory: &dyn Gpu, tiles: Rc<ground::Grid>) {
        let grid = self.options.grid.clone().filter(|grid| grid.reaches_caps());
        let url = self.options.url.clone();

        match (&mut self.caps, grid) {
            (Some(caps), Some(_)) => caps.set_url(url),
            (caps, grid) => *caps = grid.and_then(|grid| Caps::new(memory, tiles, (grid, url)).ok()),
        }
    }

    /// Its polar caps to draw: on the ground, shown
    pub fn caps(&self) -> Option<&Caps<H>> {
        let look = isard_graphic_engine::renderer::ground::GroundSource::look(self);
        let shows = self.options.ground && look.opacity > 0.0;

        self.caps.as_ref().filter(|caps| shows && caps.shows())
    }

    /// Its polar caps' images loaded and written for the globe of the frame's `view`; `redraw` asks for a frame as
    /// they arrive
    pub fn prepare_caps(&mut self, memory: &dyn Gpu, view: &isard_map::camera::View, redraw: &Rc<dyn Fn()>) {
        let look = isard_graphic_engine::renderer::ground::GroundSource::look(self);

        if let Some(caps) = &mut self.caps {
            caps.prepare(memory, view.globe.factor, (look.opacity, look.saturation), redraw);
        }
    }
}

#[cfg(all(test, feature = "native"))]
mod tests {
    use super::*;
    use crate::xyz::layer::tests::source;
    use crate::xyz::reprojection::Matrix;
    use isard_geodesy::crs::Crs;
    use isard_map::map::layer::Layer;
    use isard_rhi::memory::Numbers;

    #[test]
    fn a_frame_drawn_lets_go_the_images_copied_into_the_caps() {
        let gpu = Numbers::default();
        let mut layer = source();
        let world = Matrix {
            id: "0".into(),
            resolution: 180.0 / 256.0,
            resolution_y: 180.0 / 256.0,
            origin: [-180.0, 90.0],
            tile_width: 256.0,
            tile_height: 256.0,
            matrix_width: 2.0,
            matrix_height: 1.0,
            limits: None,
        };
        let crs = Crs::from_epsg(4326).expect("longitudes and latitudes");

        layer.options.grid = Some(Rc::new(Grid::new(vec![world], None, Box::new(crs))));
        layer.set_caps(&gpu, Rc::new(ground::Grid::new(&gpu)));

        let caps = layer.caps.as_mut().expect("a grid reaching the poles has caps");
        let mosaic = Mosaic {
            sources: Vec::new(),
            size: (1, 1),
            mesh: Vec::new(),
        };

        // The north's image arrives, copied by the frame's preparation
        caps.inbox.borrow_mut().push((0, mosaic));
        caps.prepare(&gpu, 0.0, (1.0, 1.0), &(Rc::new(|| {}) as Rc<dyn Fn()>));
        assert_eq!(caps.uploaded.len(), 1);

        layer.frame_drawn();
        assert!(layer.caps.as_ref().is_some_and(|caps| caps.uploaded.is_empty()));
    }
}
