//! The polar caps of a raster layer: past Web Mercator's last latitude (85.05°), where no tile reaches, each pole's
//! image an azimuthal view of the pole drawn from the layer's grid (longitudes and latitudes, a polar grid), laid on a
//! disc of the globe (`isard_graphic_engine::renderer::polar_caps`). The layer plans each pole from the layer's grid and fetches the
//! mosaic of its source images (`super::grid::Grid::cap`); the GPU draws the pole from it as it draws a
//! reprojected tile (`isard_graphic_engine::renderer::pages::slots::Job::Reproject`).
//! Asked for once the globe shows, kept in a target of two layers (the north, the south). Only a grid known as the
//! raster is added has caps: a COG's, read from its file with its first tile, draws nothing past that latitude.

use super::grid::Grid;
use super::host::{Aborts, FetchFailure, Mosaic, RasterHost, TileRequest};
use super::layer::RasterLayer;
use isard_graphic_engine::renderer::ground;
use isard_graphic_engine::renderer::pages::slots::{Job, SlotDrawing, SlotJobs};
use isard_graphic_engine::renderer::polar_caps::PolarCaps;
use isard_graphic_engine::streaming::retry_pause;
use isard_rhi::memory::{Gpu, TargetFormat};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// Pixels across a cap's image: some 1.1 km a pixel, finer than the globe shows it before it turns into the plane
pub const CAP_PX: u32 = 1024;

/// A pole's answer, not drawn yet: its mosaic, or why there is none for good (`FetchFailure::Missing`, `Final`)
type Inbox<H> = Rc<RefCell<Vec<(u32, Result<Mosaic<<H as RasterHost>::Image>, FetchFailure>)>>>;

/// Where a layer's caps are downloaded from: its URL template and the blank tiles of its server (`super::blank`)
type Source = (String, Rc<[(u32, u64)]>);

/// A raster layer's polar caps: their grid and source, their images, what arrived
pub struct Caps<H: RasterHost> {
    /// The layer's grid, which plans them
    grid: Rc<Grid<H>>,
    source: Source,
    /// The poles' images, drawn by the GPU, and their draws over the globe
    pub drawn: PolarCaps,
    /// The poles drawn this frame from their mosaics, before the globe reads them
    jobs: SlotJobs,
    /// Both asked for (once the globe shows), and which are in the images
    asked: bool,
    ready: [bool; 2],
    abort: Option<H::Abort>,
    inbox: Inbox<H>,
    /// Copied this frame: closed once it is submitted (`release`)
    uploaded: Vec<Mosaic<H::Image>>,
}

impl<H: RasterHost> Caps<H> {
    /// The caps of `source` in `grid`, drawn as instances of the ground's grid `tiles`, none asked for
    /// yet
    ///
    /// # Errors
    ///
    /// When the GPU makes no target of `CAP_PX` a side
    pub fn new(
        memory: &dyn Gpu,
        tiles: Rc<ground::Grid>,
        (grid, source): (Rc<Grid<H>>, Source),
    ) -> Result<Self, String> {
        let images = memory.target_layers(TargetFormat::Colors, (CAP_PX, CAP_PX), 2, false)?;

        Ok(Self {
            grid,
            source,
            drawn: PolarCaps::new(memory, tiles, images),
            jobs: SlotJobs::default(),
            asked: false,
            ready: [false; 2],
            abort: None,
            inbox: Rc::default(),
            uploaded: Vec::new(),
        })
    }

    /// The layer's source changed: its caps asked for again, the old ones shown until the new ones arrive, or it is known
    /// that there are none
    pub fn set_source(&mut self, source: Source) {
        if let Some(abort) = self.abort.take() {
            abort.abort();
        }
        self.inbox.borrow_mut().clear();
        self.source = source;
        self.asked = false;
    }

    /// Asks for both caps once the globe shows (`globe`: its factor), queues the drawing of those arrived, lists
    /// the poles there with the layer's `look` (its opacity, its saturation); read by the layer's `decoders`, `redraw`
    /// asked for as each arrives.
    /// Why a pole failed for good, when one just did
    pub fn prepare(
        &mut self,
        memory: &dyn Gpu,
        globe: f64,
        look: (f32, f32),
        (decoders, redraw): (&Rc<H::Decoders>, &Rc<dyn Fn()>),
    ) -> Option<Rc<str>> {
        if globe > 0.0 && !self.asked {
            self.request(decoders, redraw);
        }

        let mut failed = None;

        for (pole, answer) in self.inbox.borrow_mut().drain(..) {
            let mut mosaic = match answer {
                Ok(mosaic) => mosaic,
                Err(failure) => {
                    if let FetchFailure::Final(why) = failure {
                        failed = Some(why);
                    }
                    self.ready[pole as usize] = false;
                    continue;
                }
            };
            let picture = mosaic.picture(memory);

            self.ready[pole as usize] = picture.is_ok();
            if let Ok(picture) = picture {
                self.jobs.push(Job::Reproject {
                    slot: pole as u16,
                    mosaic: picture,
                    mesh: std::mem::take(&mut mosaic.mesh),
                });
            }
            self.uploaded.push(mosaic);
        }
        self.jobs.prepare(memory, CAP_PX);

        self.drawn.prepare(memory, look, self.ready);

        failed
    }

    /// Whether a pole's image is there
    #[must_use]
    pub fn shows(&self) -> bool {
        self.ready.contains(&true)
    }

    /// The poles to draw this frame, as the frame draws a pool's slots (`isard_graphic_engine::renderer::pages::slots`)
    #[must_use]
    pub fn drawing(&self) -> SlotDrawing<'_> {
        SlotDrawing {
            jobs: &self.jobs,
            pool: self.drawn.images(),
        }
    }

    /// Closes the images copied this frame, once it is submitted
    pub fn release(&mut self) {
        self.uploaded.clear();
    }

    /// Asks for both caps; one the source has nothing for stays the globe's color
    fn request(&mut self, decoders: &Rc<H::Decoders>, redraw: &Rc<dyn Fn()>) {
        let Some(abort) = H::Abort::start() else {
            return;
        };

        self.asked = true;
        for pole in 0..2 {
            let (grid, (url, blank), abort, decoders, inbox, redraw) = (
                self.grid.clone(),
                self.source.clone(),
                abort.clone(),
                Rc::clone(decoders),
                self.inbox.clone(),
                redraw.clone(),
            );

            H::spawn(async move {
                let answer = cap(&grid, (&url, &blank), pole == 0, (&abort, &*decoders)).await;

                if !abort.aborted() {
                    inbox.borrow_mut().push((pole, answer));
                    redraw();
                }
            });
        }
        self.abort = Some(abort);
    }
}

/// The mosaic of a pole, asked again as a tile is (`isard_graphic_engine::streaming`) while it fails for a reason that
/// may pass, after `retry_pause`. A refusal is not said here: the layer's tiles, of the same URL, meet it too and say it
/// once (`RasterLayer::say_failure`)
async fn cap<H: RasterHost>(
    grid: &Grid<H>,
    (url, blank): (&str, &Rc<[(u32, u64)]>),
    north: bool,
    (abort, decoders): (&H::Abort, &H::Decoders),
) -> Result<Mosaic<H::Image>, FetchFailure> {
    let responded = Cell::new(false);
    let mut request = TileRequest {
        url,
        abort,
        responded: &responded,
        reload: false,
        urgent: false,
        decoders,
    };
    let mut failures = 0_u32;

    loop {
        match grid.cap(north, CAP_PX, blank, &request).await {
            Err(
                FetchFailure::Transient
                | FetchFailure::Unread(_)
                | FetchFailure::Throttled
                | FetchFailure::Refused(_),
            ) if !abort.aborted() => {
                H::sleep(retry_pause(failures)).await;
                failures = failures.saturating_add(1);
                request.reload = true;
            }
            answer => return answer,
        }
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
        let source = (self.options.url.clone(), self.blank_tiles());

        match (&mut self.caps, grid) {
            (Some(caps), Some(_)) => caps.set_source(source),
            (caps, grid) => *caps = grid.and_then(|grid| Caps::new(memory, tiles, (grid, source)).ok()),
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

        let look = (look.opacity, look.saturation);
        let reading = (&self.decoders, redraw);

        let failed = self
            .caps
            .as_mut()
            .and_then(|caps| caps.prepare(memory, view.globe.factor, look, reading));

        if let Some(why) = failed {
            self.say_failure(&why);
        }
    }
}

#[cfg(all(test, feature = "native"))]
mod tests {
    use super::*;
    use crate::xyz::layer::tests::source;
    use crate::xyz::reprojection::Matrix;
    use isard_geodesy::crs::Crs;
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
        caps.inbox.borrow_mut().push((0, Ok(mosaic)));
        caps.prepare(
            &gpu,
            0.0,
            (1.0, 1.0),
            (&Rc::default(), &(Rc::new(|| {}) as Rc<dyn Fn()>)),
        );
        assert_eq!(caps.uploaded.len(), 1);

        layer.frame_drawn();
        assert!(layer.caps.as_ref().is_some_and(|caps| caps.uploaded.is_empty()));

        // The new source has nothing at that pole: the old one's image goes
        let caps = layer.caps.as_mut().expect("its caps");

        assert!(caps.shows());
        caps.set_source(("https://other.test/{z}/{x}/{y}".into(), Rc::from([])));
        assert!(caps.shows(), "until it is known");
        caps.inbox.borrow_mut().push((0, Err(FetchFailure::Missing)));
        caps.prepare(
            &gpu,
            0.0,
            (1.0, 1.0),
            (&Rc::default(), &(Rc::new(|| {}) as Rc<dyn Fn()>)),
        );
        assert!(!caps.shows());
    }
}
