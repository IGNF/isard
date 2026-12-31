//! The relief as its raster layer loads it (`Relief`, an `AltitudeSource` of `crate::xyz`): each tile's altitudes read by
//! the relief's source (`super::source`), what that source downloads fetched and decoded by the raster's host, then its
//! no-data marked and the geoid height added.

use super::altitudes::{fill_no_data, mark_no_data, no_data, to_ellipsoid};
use super::presets::TerrainOptions;
use super::source::{Downloads, ReliefSource};
use crate::xyz::attempt::AltitudeSource;
use crate::xyz::file_grid::FileGrid;
use crate::xyz::host::{DrawsTiles, FetchFailure, RasterHost, TileRequest, with_timeouts};
use isard_geodesy::body::Body;
use isard_map::camera::tiles::TileId;
use isard_map::ground::kept::SIDE;
use std::rc::Rc;

/// A relief: its source (`super::source`) and the application's loaders it reads some sources with
pub struct Relief<H: RasterHost> {
    /// Its options, as given (their exaggeration aside)
    pub options: TerrainOptions,
    /// Where its altitudes come from
    pub source: ReliefSource,
    /// The body it is of: the altitudes under its lowest ground are no-data
    pub body: Body,
    /// Altitudes raised by the French geoid height, to heights above the ellipsoid (those of 3D Tiles)
    pub geoid: bool,
    /// The application's loaders, by the index its options give them
    pub loaders: Vec<H::TileLoader>,
    /// The grids of its files (COGs, `GeoPackage`s), each read with its first tile, by the index its options give them
    pub file_grids: Vec<Rc<FileGrid<H>>>,
    /// The credits of its models
    pub credits: Vec<String>,
}

/// Shared by the requests of its tiles
impl<H: RasterHost> AltitudeSource<H> for Rc<Relief<H>> {
    async fn altitudes(
        &self,
        tile: TileId,
        request: &TileRequest<'_, H::Abort>,
        decoders: &H::Decoders,
    ) -> Result<Option<Vec<f32>>, FetchFailure> {
        let downloads = HostDownloads {
            relief: self,
            request,
            decoders,
        };
        let Some(mut heights) = self.source.altitudes(tile, &downloads).await? else {
            return Ok(None);
        };

        // Filled as the tile enters the pool (`fill`), when the coarser tiles loaded around it are known
        mark_no_data(&mut heights, no_data(&self.body));
        if self.geoid {
            to_ellipsoid(tile, &mut heights);
        }

        Ok(Some(heights))
    }

    fn fill(&self, heights: &mut [f32], tile: TileId, ancestor: Option<(TileId, &[f32])>) {
        fill_no_data(heights, tile, ancestor);
    }

    fn raised_by_geoid(&self) -> bool {
        self.geoid
    }
}

/// What a relief's source downloads with: the host, with the attempt's request, or one of its own for what several tiles
/// wait for (a tile its finer ones are cut from, a DTED cell)
struct HostDownloads<'a, H: RasterHost> {
    relief: &'a Relief<H>,
    request: &'a TileRequest<'a, H::Abort>,
    decoders: &'a H::Decoders,
}

impl<H: RasterHost> HostDownloads<'_, H> {
    /// What `load` gives for `url`, with the attempt's abort, or, when several tiles wait for it (`shared`), an abort
    /// and timeouts of its own; no tile there is none
    async fn load<T>(
        &self,
        url: &str,
        shared: bool,
        load: impl AsyncFnOnce(&TileRequest<'_, H::Abort>) -> Result<T, FetchFailure>,
    ) -> Result<Option<T>, FetchFailure> {
        let loaded = if shared {
            with_timeouts::<H, _>(url, self.request.reload, self.request.urgent, load).await
        } else {
            load(&TileRequest { url, ..*self.request }).await
        };

        match loaded {
            Ok(value) => Ok(Some(value)),
            Err(FetchFailure::Missing) => Ok(None),
            Err(error) => Err(error),
        }
    }
}

impl<H: RasterHost> Downloads for HostDownloads<'_, H> {
    fn waits_for_shared(&self) {
        self.request.responded.set(true);
    }

    async fn bytes(&self, url: &str, shared: bool) -> Result<Option<Vec<u8>>, FetchFailure> {
        self.load(url, shared, async |request| H::fetch_bytes(request).await)
            .await
    }

    async fn pixels(&self, url: &str, shared: bool) -> Result<Option<Vec<u8>>, FetchFailure> {
        self.load(url, shared, async |request| {
            let encoded = H::fetch_encoded_image(request, &[]).await?;

            H::decode_pixels(encoded, SIDE as u32, self.decoders, request.abort).await
        })
        .await
    }

    async fn loader(&self, loader: usize, tile: TileId, shared: bool) -> Result<Option<Vec<f32>>, FetchFailure> {
        let Some(loader) = self.relief.loaders.get(loader) else {
            return Err(FetchFailure::Final(
                format!("the relief: no loader {loader} given with it").into(),
            ));
        };

        self.load(self.request.url, shared, async |request| {
            // The application's answer comes whole: only its whole time counts
            request.responded.set(true);
            loader.heights(tile, request.abort).await
        })
        .await
    }

    async fn file(&self, grid: usize, file: (&str, &str), tile: TileId) -> Result<Option<Vec<f32>>, FetchFailure> {
        let Some(file_grid) = self.relief.file_grids.get(grid) else {
            return Err(FetchFailure::Final(
                format!("the relief: no grid {grid} given with it").into(),
            ));
        };

        self.load(file.0, false, async |request| {
            file_grid.heights(file, tile, request).await
        })
        .await
    }
}

#[cfg(all(test, feature = "native"))]
mod tests {
    use super::*;
    use crate::relief::composed::{Extent, TerrainMode};
    use crate::relief::source::{Altitudes, Source};
    use crate::xyz::host::{ANSWER_TIMEOUT_MS, BODY_TIMEOUT_MS};
    use crate::xyz::native::Abort;
    use crate::xyz::scripted::{self, Answer, Scripted};
    use std::cell::{Cell, RefCell};

    /// The tile of the source's finest level (5) the tiles asked for are cut from
    const ANCESTOR: &str = "https://relief.test/5/16/11";

    fn relief(altitudes: Altitudes) -> Rc<Relief<Scripted>> {
        composed([altitudes])
    }

    fn composed<const N: usize>(altitudes: [Altitudes; N]) -> Rc<Relief<Scripted>> {
        let sources = altitudes
            .map(|altitudes| Source {
                altitudes,
                max_z: 5,
                extent: Extent::default(),
                mode: TerrainMode::Replace,
            })
            .to_vec();

        Rc::new(Relief {
            options: TerrainOptions::default(),
            source: ReliefSource::new(sources, true, &Body::EARTH),
            body: Body::EARTH,
            geoid: false,
            loaders: Vec::new(),
            file_grids: Vec::new(),
            credits: Vec::new(),
        })
    }

    fn grids() -> Rc<Relief<Scripted>> {
        relief(Altitudes::Grid("https://relief.test/{z}/{x}/{y}".to_owned()))
    }

    /// The altitudes of a tile, once they came or not
    type Got = Option<Result<Option<Vec<f32>>, FetchFailure>>;

    /// A tile asked for: its abort, whether it counts as answered, what it got
    #[derive(Clone, Default)]
    struct Asked {
        abort: Abort,
        responded: Rc<Cell<bool>>,
        got: Rc<RefCell<Got>>,
    }

    impl Asked {
        fn failure(&self) -> Option<FetchFailure> {
            self.got.borrow().as_ref()?.as_ref().err().cloned()
        }

        /// The altitude of its first pixel
        fn altitude(&self) -> Option<f32> {
            self.got
                .borrow()
                .as_ref()?
                .as_ref()
                .ok()?
                .as_ref()
                .map(|heights| heights[0])
        }

        fn waits(&self) -> bool {
            self.got.borrow().is_none()
        }
    }

    /// Tile 6/`x`/22 asked for, run by `scripted::pass` as the layer's task is
    fn ask(relief: &Rc<Relief<Scripted>>, x: u32) -> Asked {
        let asked = Asked::default();
        let (relief, task) = (relief.clone(), asked.clone());

        Scripted::spawn(async move {
            let request = TileRequest {
                url: "",
                abort: &task.abort,
                responded: &task.responded,
                reload: false,
                urgent: false,
            };
            let got = relief.altitudes(TileId::new(6, x, 22), &request, &()).await;

            *task.got.borrow_mut() = Some(got);
        });

        asked
    }

    /// A grid of 7 m
    fn seven_metres() -> Vec<u8> {
        7f32.to_le_bytes().repeat(SIDE * SIDE)
    }

    #[test]
    fn a_shared_tile_that_hangs_is_given_up_once_for_those_that_wait_then_asked_again() {
        let relief = grids();

        scripted::answer(ANCESTOR, Answer::Hangs);
        let waiting = [ask(&relief, 32), ask(&relief, 33)];

        scripted::pass(ANSWER_TIMEOUT_MS - 1.0);
        assert!(waiting.iter().all(Asked::waits));
        // Their own answer timeout does not cut them: it is the shared request's
        assert!(waiting.iter().all(|tile| tile.responded.get()));

        scripted::pass(1.0);
        for tile in &waiting {
            assert_eq!(tile.failure(), Some(FetchFailure::Transient));
        }
        assert_eq!(scripted::asked(), [ANCESTOR]);

        scripted::answer(ANCESTOR, Answer::Body(0.0, seven_metres()));
        let again = [ask(&relief, 32), ask(&relief, 33)];

        scripted::pass(0.0);
        assert_eq!(again.each_ref().map(Asked::altitude), [Some(7.0); 2]);
        assert_eq!(scripted::asked(), [ANCESTOR; 2]);
    }

    #[test]
    fn a_shared_tile_goes_on_downloading_past_the_answer_timeout_and_the_cancel_of_the_first_that_asked() {
        let relief = grids();

        scripted::answer(ANCESTOR, Answer::Body(30_000.0, seven_metres()));
        let (first, second) = (ask(&relief, 32), ask(&relief, 33));

        scripted::pass(ANSWER_TIMEOUT_MS + 1.0);
        first.abort.abort();
        assert!(second.waits());
        scripted::pass(20_000.0);
        assert_eq!(second.altitude(), Some(7.0));

        // Kept for the next
        let third = ask(&relief, 32);

        scripted::pass(0.0);
        assert_eq!(third.altitude(), Some(7.0));
        assert_eq!(scripted::asked(), [ANCESTOR]);
    }

    #[test]
    fn a_shared_tile_whose_body_never_ends_is_given_up() {
        let relief = grids();

        scripted::answer(ANCESTOR, Answer::Body(f64::INFINITY, Vec::new()));
        let tile = ask(&relief, 32);

        scripted::pass(ANSWER_TIMEOUT_MS);
        assert!(tile.waits());
        scripted::pass(BODY_TIMEOUT_MS - ANSWER_TIMEOUT_MS);
        assert_eq!(tile.failure(), Some(FetchFailure::Transient));
    }

    #[test]
    fn a_composed_relief_keeps_no_pit_at_the_edge_of_a_coverage() {
        // Served at 2000 m on its west half; at the edge a column mixed with the no-data of its east half
        let served: Vec<u8> = (0..SIDE * SIDE)
            .flat_map(|k| {
                match k % SIDE {
                    column if column < 64 => 2000.0f32,
                    64 => -700.0,
                    _ => -99_999.0,
                }
                .to_le_bytes()
            })
            .collect();
        let grid = Altitudes::Grid("https://relief.test/{z}/{x}/{y}".to_owned());
        let relief = composed([Altitudes::Height(1000.0), grid]);

        scripted::answer(ANCESTOR, Answer::Body(0.0, served));
        let tile = ask(&relief, 32);

        scripted::pass(0.0);
        let got = tile.got.borrow();
        let heights = got.as_ref().unwrap().as_ref().unwrap().as_ref().unwrap();

        assert_eq!((heights[0], heights[SIDE - 1]), (2000.0, 1000.0));
        assert!(heights.iter().all(|h| (1000.0..=2000.0).contains(h)));
    }

    #[test]
    fn a_dted_cell_that_cannot_be_read_is_downloaded_once() {
        let cell = "https://relief.test/n45.dt1";
        let relief = relief(Altitudes::Dted(cell.to_owned()));

        scripted::answer(cell, Answer::Body(0.0, b"<html>".to_vec()));
        for x in [32, 33] {
            let tile = ask(&relief, x);

            scripted::pass(0.0);
            let Some(FetchFailure::Final(why)) = tile.failure() else {
                panic!("a failure for good: {:?}", tile.failure());
            };

            assert!(why.contains(cell) && why.contains("not a DTED file"), "{why}");
        }
        assert_eq!(scripted::asked(), [cell]);
    }
}
