//! The polar caps of a raster layer: past Web Mercator's last latitude (85.05°), where no tile reaches, each pole's
//! image an azimuthal view of the pole drawn from the layer's grid (longitudes and latitudes, a polar grid), laid on a
//! disc of the globe (`isard_graphic_engine::renderer::polar_caps`). The engine plans each pole from the layer's grid and fetches the
//! mosaic of its source images (`isard_layers::xyz::grid::Grid::cap`); the GPU draws the pole from it as it draws a
//! reprojected tile (`isard_graphic_engine::renderer::pages::slots::Job::Reproject`).
//! Asked for once the globe shows, kept in a target of two layers (the north, the south).

use crate::host::{Abort, Image};
use isard_graphic_engine::renderer::ground;
use isard_graphic_engine::renderer::pages::slots::{Job, MaskJobs, Masking};
use isard_graphic_engine::renderer::polar_caps::PolarCaps;
use isard_layers::xyz::host::{Aborts, Mosaic};
use isard_rhi::memory::{Gpu, TargetFormat};
use isard_rhi::wgpu::memory::Memory;
use std::cell::RefCell;
use std::rc::Rc;

/// A grid of the host the crate is built for
type Grid = isard_layers::xyz::grid::Grid<crate::host::Platform>;

/// Pixels across a cap's image: some 1.1 km a pixel, finer than the globe shows it before it turns into the plane
pub const CAP_PX: u32 = 1024;

/// A pole's mosaic arrived, not drawn yet
type Inbox = Rc<RefCell<Vec<(u32, Mosaic<Image>)>>>;

/// A raster layer's polar caps: their grid and source, their images, what arrived
pub struct Caps {
    /// The layer's grid, which plans them
    grid: Rc<Grid>,
    /// The layer's URL template, their source tiles'
    url: String,
    /// The poles' images, drawn by the GPU, and their draws over the globe
    pub drawn: PolarCaps,
    /// The poles drawn this frame from their mosaics, before the globe reads them
    jobs: MaskJobs,
    /// Both asked for (once the globe shows), and which are in the images
    asked: bool,
    ready: [bool; 2],
    abort: Option<Abort>,
    inbox: Inbox,
    /// Copied this frame: closed once it is submitted (`release`)
    uploaded: Vec<Mosaic<Image>>,
}

impl Caps {
    /// The caps of a source at `url` in `grid`, drawn as instances of the ground's grid `tiles`, none asked for
    /// yet
    ///
    /// # Errors
    ///
    /// When the GPU makes no target of `CAP_PX` a side
    pub fn new(memory: &Memory, tiles: Rc<ground::Grid>, (grid, url): (Rc<Grid>, String)) -> Result<Self, String> {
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
    pub fn prepare(&mut self, memory: &Memory, globe: f64, look: (f32, f32), redraw: &Rc<dyn Fn()>) {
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
        let Some(abort) = Abort::start() else {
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

            isard_system::platform::spawn(async move {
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

impl Drop for Caps {
    fn drop(&mut self) {
        if let Some(abort) = self.abort.take() {
            abort.abort();
        }
        self.inbox.borrow_mut().clear();
        self.release();
    }
}
