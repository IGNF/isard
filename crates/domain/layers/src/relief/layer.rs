//! The relief: a raster layer whose tiles are altitudes (`ReliefLayer`), from `setTerrain`'s options to the altitudes of
//! each tile. Read here, in order:
//!
//! 1. `set_terrain` makes it from the options, with the application's loaders and its files' grids (`from_options`);
//!    a change of exaggeration alone keeps the relief in place and its tiles (`is_relief`).
//! 2. Its tiles are then chosen, asked for, downloaded and uploaded as those of any raster: that is read in
//!    `crate::xyz::layer` (`stream`, `request`, `download`, `take_arrivals`, `upload`), not here.
//! 3. In place of an image, `download` asks `Relief` for a tile's altitudes (`AltitudeSource::altitudes`): they are
//!    found in the relief's sources, their no-data marked and the geoid's height added.
//! 4. The sources (`ReliefSource`) give a tile as their only one serves it, or several composed (`composed`). A source
//!    is raw grids (`grid`), PNG tiles in an encoding (`encodings`), a DTED cell read once (`dted`), the values of a
//!    file's tiles in its own grid (`xyz::file_grid`: a COG, a `GeoPackage`'s elevations) or the application's loader.
//! 5. `Downloads` fetches what they need through the raster's host.
//!
//! The ground's vertex shader then lifts the ground by the altitudes uploaded (`isard_graphic_engine::renderer::ground`).

use super::altitudes::{fill_no_data, mark_no_data, no_data, to_ellipsoid};
use super::composed::{self, Coverage, Extent, Layer, TerrainMode};
use super::dted::{self, Cell};
use super::encodings::{self, Encoding};
use super::presets::{self, TerrainOptions};
use super::{grid, terrain_geoid, terrain_levels};
use crate::tile_template::tile_url;
use crate::xyz::file_grid::FileGrid;
use crate::xyz::host::{DrawsTiles, FetchFailure, RasterHost, TileRequest, with_timeouts};
use crate::xyz::kept::Kept;
use crate::xyz::layer::{RasterLayer, RasterOptions, UNCLIPPED};
use crate::xyz::raster_download::AltitudeSource;
use isard_geodesy::body::Body;
use isard_graphic_engine::renderer::ground::Look;
use isard_map::camera::tiles::TileId;
use isard_map::ground::kept::SIDE;
use isard_rhi::memory::Gpu;
use isard_system::FetchError;
use std::rc::Rc;

/// Sets the relief of `map` under its raster layers (`map.setTerrain`), from its JSON (`TerrainOptions::from_json`:
/// `true`, a model's name, the options with their exaggeration); none, or `false`, turns it off. Some of its sources
/// are read by the application's `loaders` and the grids of its files (`file_grids`), by the index its options give
/// them. When only the exaggeration changes, the relief in place keeps its tiles. `redraw` asks the host for a frame as
/// its tiles arrive. Its credits returned. The one setting of the relief, for the page's engine and the native
/// application
///
/// # Errors
///
/// Not the JSON of a relief, or a relief that cannot be (`presets::resolve`)
pub fn set_terrain<L: ?Sized, H: RasterHost>(
    map: &mut isard_map::map::Map<L, ReliefLayer<H>>,
    memory: &dyn Gpu,
    terrain: Option<&str>,
    loaders: Vec<H::TileLoader>,
    file_grids: Vec<Rc<FileGrid<H>>>,
    redraw: Rc<dyn Fn()>,
) -> Result<Vec<String>, String> {
    let given = match terrain {
        Some(json) => TerrainOptions::from_json(json).map_err(|e| format!("isard: {e}"))?,
        None => None,
    };
    let Some(mut options) = given else {
        map.terrain = None;
        return Ok(Vec::new());
    };
    // The exaggeration is the map's: the same relief more or less exaggerated keeps its tiles
    let exaggeration = options.exaggeration.take().unwrap_or(1.0).max(0.0) as f32;
    let body = map.nav.camera.body;

    match &mut map.terrain {
        Some((source, current)) if source.is_relief(&options, &body, &loaders) => *current = exaggeration,
        _ => {
            map.terrain = Some((
                ReliefLayer::from_options(memory, options, body, (loaders, file_grids), redraw)?,
                exaggeration,
            ));
        }
    }

    Ok(map
        .terrain
        .as_ref()
        .map_or_else(Vec::new, |(source, _)| source.credits().to_vec()))
}

impl<H: RasterHost> ReliefLayer<H> {
    /// The relief of `options` (their exaggeration aside: the map's) on `body`, some of its sources read by the page's
    /// `loaders` and the grids of its files; `redraw` asks its host for a frame (`RasterLayer::new`). The one making of
    /// a relief, for the page's engine and the native application (`set_terrain`)
    ///
    /// # Errors
    ///
    /// A relief that cannot be (`presets::resolve`)
    pub fn from_options(
        memory: &dyn Gpu,
        options: TerrainOptions,
        body: Body,
        (loaders, file_grids): (Vec<H::TileLoader>, Vec<Rc<FileGrid<H>>>),
        redraw: Rc<dyn Fn()>,
    ) -> Result<Self, String> {
        let resolved = presets::resolve(&options, &body).map_err(|e| format!("isard: {e}"))?;
        let (min_z, max_z) = terrain_levels(&body, Some(resolved.max_z));
        let source = Self::new(
            memory,
            RasterOptions {
                // Its tiles come from its sources (`Relief::source`), not from a template
                url: String::new(),
                min_z,
                max_z,
                ground: true,
                relief: Some(Rc::new(Relief {
                    options,
                    source: resolved.source,
                    body,
                    geoid: terrain_geoid(resolved.geoid, &body),
                    loaders,
                    file_grids,
                    credits: resolved.credits,
                })),
                body,
                size: SIDE as i32,
                loader: None,
                grid: None,
                cog: None,
                blank: Rc::from([]),
            },
            Look {
                opacity: 1.0,
                saturation: 1.0,
                clip: UNCLIPPED,
            },
            redraw,
        );

        Ok(source)
    }

    /// The credits of its models, a relief's
    #[must_use]
    pub fn credits(&self) -> &[String] {
        self.options.relief.as_ref().map_or(&[], |relief| &relief.credits)
    }

    /// Whether it is the relief of these options on `body`, read with these loaders (its COGs are named by its
    /// options): only its exaggeration may change
    #[must_use]
    pub fn is_relief(&self, options: &TerrainOptions, body: &Body, loaders: &[H::TileLoader]) -> bool {
        self.options.body == *body
            && self
                .options
                .relief
                .as_ref()
                .is_some_and(|relief| relief.options == *options && relief.loaders == loaders)
    }
}

/// The relief of a map: a raster layer whose tiles take their altitudes from a `Relief` (its `AltitudeSource`, below)
pub type ReliefLayer<H> = RasterLayer<H, Rc<Relief<H>>>;

/// A relief: its sources and the application's loaders it reads some sources with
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
    async fn altitudes(&self, tile: TileId, request: &TileRequest<'_, H>) -> Result<Option<Vec<f32>>, FetchFailure> {
        let downloads = Downloads { relief: self, request };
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

/// Where a source's altitudes come from
#[derive(Clone, Debug, PartialEq)]
pub enum Altitudes {
    /// Raw grids at a URL template (`{z}`, `{x}`, `{y}` or `{bbox}`, `grid`)
    Grid(String),
    /// PNG tiles at a URL template, their altitudes in their colors; below `floor` raised to it
    Encoded {
        /// Their template
        url: String,
        /// How their colors encode altitudes
        encoding: Encoding,
        /// The lowest altitude kept
        floor: Option<f32>,
    },
    /// A DTED cell at a URL, read whole on first use
    Dted(String),
    /// The application's loader of this index, among those given with the relief
    Loader(usize),
    /// The values of a file read by ranges, in its own grid: a Cloud-Optimized `GeoTIFF` (`xyz::cog`), a `GeoPackage`
    /// (`xyz::archive::geopackage::elevations`)
    File {
        /// The index of its grid among those given with the relief
        grid: usize,
        /// Its URL
        url: String,
        /// The template of its tiles
        tiles: String,
    },
    /// A constant in metres
    Height(f64),
}

/// A source of the relief: its altitudes, its finest level, where it applies and how it lays them over those before it
#[derive(Clone, Debug, PartialEq)]
pub struct Source {
    /// Where they come from
    pub altitudes: Altitudes,
    /// Its finest level: finer, its tiles are cut from those of this level
    pub max_z: u8,
    /// Where it applies
    pub extent: Extent,
    /// How it lays its altitudes over those before it
    pub mode: TerrainMode,
}

/// A tile's altitudes, shared by the tiles cut from it
type SharedTile = Rc<[f32]>;

/// The tiles of the levels sources stop at, kept for the finer tiles cut from them
const KEPT_TILES: usize = 64;

/// A relief's sources and what it keeps of them: the tiles its finer ones are cut from, its DTED cells
pub struct ReliefSource {
    sources: Vec<Source>,
    /// Several sources laid over each other (`composed`), rather than one served as it is
    composed: bool,
    body: Body,
    /// The tiles at a source's finest level, by source, column and row
    kept: Kept<(usize, u32, u32), Option<SharedTile>, FetchFailure>,
    /// The DTED cells read, by source
    cells: Kept<usize, Rc<Cell>, FetchFailure>,
}

impl ReliefSource {
    /// A relief of `sources` on `body`: one served as it is, or several `composed`
    #[must_use]
    pub fn new(sources: Vec<Source>, composed: bool, body: &Body) -> Self {
        Self {
            sources,
            composed,
            body: *body,
            kept: Kept::new(KEPT_TILES),
            cells: Kept::new(usize::MAX),
        }
    }

    /// Its sources
    #[must_use]
    pub fn sources(&self) -> &[Source] {
        &self.sources
    }

    /// The altitudes of `tile` (`SIDE` × `SIDE`, rows from the north), as its sources serve them or composed (NaN where
    /// none has one); None where there is no tile
    ///
    /// # Errors
    ///
    /// A download failed, or its body is not what it should be
    pub async fn altitudes<H: RasterHost>(
        &self,
        tile: TileId,
        downloads: &Downloads<'_, H>,
    ) -> Result<Option<Vec<f32>>, FetchFailure> {
        if !self.composed {
            return self.load(0, tile, false, downloads).await;
        }

        let below = f64::from(no_data(&self.body));
        let coverages: Vec<Coverage> = self
            .sources
            .iter()
            .map(|s| composed::coverage(&s.extent, tile))
            .collect();
        let mut grids: Vec<Option<Rc<[f32]>>> = vec![None; self.sources.len()];
        // From the top down, until a source replaces every altitude under it: those below it are not fetched (inland,
        // the IGN's relief alone over the worldwide one; at a border or the coast, both)
        let mut first = 0;

        for k in (0..self.sources.len()).rev() {
            if coverages[k] == Coverage::Nowhere {
                continue;
            }
            grids[k] = self.cut_to_level(k, tile, downloads).await?;
            if self.layer(k, &coverages, &grids).hides_those_under(below) {
                first = k;
                break;
            }
        }

        let layers: Vec<Layer> = (first..self.sources.len())
            .map(|k| self.layer(k, &coverages, &grids))
            .collect();

        Ok(composed::compose(&layers, below))
    }

    /// Source `k`'s part of a tile
    fn layer<'a>(&self, k: usize, coverages: &'a [Coverage], grids: &'a [Option<Rc<[f32]>>]) -> Layer<'a> {
        let source = &self.sources[k];

        Layer {
            coverage: &coverages[k],
            grid: grids[k].as_deref(),
            height: match source.altitudes {
                Altitudes::Height(height) => Some(height),
                _ => None,
            },
            mode: source.mode,
        }
    }

    /// Source `k`'s altitudes of `tile`: finer than its finest level, the part of its tile of that level, which is
    /// downloaded once for all the tiles cut from it
    async fn cut_to_level<H: RasterHost>(
        &self,
        k: usize,
        tile: TileId,
        downloads: &Downloads<'_, H>,
    ) -> Result<Option<Rc<[f32]>>, FetchFailure> {
        let max_z = self.sources[k].max_z;

        if tile.z <= max_z {
            return Ok(self.load(k, tile, false, downloads).await?.map(Rc::from));
        }

        let levels = tile.z - max_z;
        let ancestor = TileId {
            z: max_z,
            x: tile.x >> levels,
            y: tile.y >> levels,
        };

        downloads.waits_for_shared();

        let grid = self
            .kept
            .get((k, ancestor.x, ancestor.y), async {
                Ok(self.load(k, ancestor, true, downloads).await?.map(Rc::from))
            })
            .await?;

        Ok(grid.map(|grid| Rc::from(composed::cut_from_ancestor(&grid, ancestor, tile))))
    }

    /// Source `k`'s altitudes of `tile` as it serves them
    async fn load<H: RasterHost>(
        &self,
        k: usize,
        tile: TileId,
        shared: bool,
        downloads: &Downloads<'_, H>,
    ) -> Result<Option<Vec<f32>>, FetchFailure> {
        let at = |template: &str| tile_url(template, (tile.z, tile.x, tile.y), &self.body);

        match &self.sources[k].altitudes {
            Altitudes::Grid(template) => {
                let url = at(template);

                match downloads.bytes(&url, shared).await? {
                    Some(bytes) => {
                        let mut heights = grid::read(&bytes).map_err(|e| unreadable(&url, &e))?;

                        // Before it is composed: the altitudes under it would hide its no-data, and the pixels around
                        // mixed with it would stay as pits
                        if self.composed {
                            mark_no_data(&mut heights, no_data(&self.body));
                        }

                        Ok(Some(heights))
                    }
                    None => Ok(None),
                }
            }
            Altitudes::Encoded { url, encoding, floor } => Ok(downloads
                .pixels(&at(url), shared)
                .await?
                .map(|rgba| encodings::altitudes(&rgba, *encoding, *floor))),
            Altitudes::Dted(url) => {
                downloads.waits_for_shared();

                let cell = self
                    .cells
                    .get(k, async {
                        // A file that is not there or cannot be read is kept like the cell read, not asked for again
                        // until the relief is set anew; a refusal or a failure that may pass is not (`Kept`)
                        let Some(bytes) = downloads.bytes(url, true).await? else {
                            return Err(unreadable(url, &"no file there"));
                        };

                        dted::parse(&bytes).map(Rc::new).map_err(|e| unreadable(url, &e))
                    })
                    .await?;

                Ok(cell.tile(tile))
            }
            Altitudes::Loader(loader) => downloads.loader(*loader, tile, shared).await,
            Altitudes::File { grid, url, tiles } => downloads.file(*grid, (url, tiles), tile).await,
            Altitudes::Height(_) => Ok(None),
        }
    }
}

/// The failure of a body that is not what it should be (a grid, a DTED cell): the same bytes would come again
fn unreadable(url: &str, why: &dyn std::fmt::Display) -> FetchFailure {
    FetchFailure::of(url, &FetchError::Unreadable(why.to_string()))
}

/// What a relief's source downloads with: the host, with the attempt's request, or one of its own for what several tiles
/// wait for (a tile its finer ones are cut from, a DTED cell)
pub struct Downloads<'a, H: RasterHost> {
    /// The relief, for its loaders and the grids of its files
    pub relief: &'a Relief<H>,
    /// The attempt's request (its URL aside: each source has its own)
    pub request: &'a TileRequest<'a, H>,
}

impl<H: RasterHost> Downloads<'_, H> {
    /// What `load` gives for `url`, with the attempt's abort, or, when several tiles wait for it (`shared`), an abort
    /// and timeouts of its own; no tile there is none
    async fn ask_host<T>(
        &self,
        url: &str,
        shared: bool,
        load: impl AsyncFnOnce(&TileRequest<'_, H>) -> Result<T, FetchFailure>,
    ) -> Result<Option<T>, FetchFailure> {
        let loaded = if shared {
            let asked = (self.request.reload, self.request.urgent);

            with_timeouts::<H, _>(url, self.request.decoders, asked, load).await
        } else {
            load(&TileRequest { url, ..*self.request }).await
        };

        match loaded {
            Ok(value) => Ok(Some(value)),
            Err(FetchFailure::Missing) => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// The tile asked for now waits for a value several tiles share, whose download has timeouts of its own
    fn waits_for_shared(&self) {
        self.request.responded.set(true);
    }

    /// The body at `url`; None where there is nothing (204, 404, 410). `shared`: several tiles wait for it, so it is
    /// not cancelled with the tile that asked first, and has timeouts of its own
    async fn bytes(&self, url: &str, shared: bool) -> Result<Option<Vec<u8>>, FetchFailure> {
        self.ask_host(url, shared, async |request| H::fetch_bytes(request).await)
            .await
    }

    /// The image at `url` decoded into `SIDE` × `SIDE` RGBA pixels, straight alpha, its colors as they are (another
    /// size resized to the nearest pixel); None where there is nothing
    async fn pixels(&self, url: &str, shared: bool) -> Result<Option<Vec<u8>>, FetchFailure> {
        self.ask_host(url, shared, async |request| {
            let encoded = H::fetch_encoded_image(request, &[]).await?;

            H::decode_pixels(encoded, SIDE as u32, request.decoders, request.abort).await
        })
        .await
    }

    /// Tile `tile` from the application's loader `loader`; None where it has none
    async fn loader(&self, loader: usize, tile: TileId, shared: bool) -> Result<Option<Vec<f32>>, FetchFailure> {
        let Some(loader) = self.relief.loaders.get(loader) else {
            return Err(FetchFailure::Final(
                format!("the relief: no loader {loader} given with it").into(),
            ));
        };

        self.ask_host(self.request.url, shared, async |request| {
            // The application's answer comes whole: only its whole time counts
            request.responded.set(true);
            loader.heights(tile, request.abort).await
        })
        .await
    }

    /// Tile `tile` from the values of `file` (its URL, the template of its tiles), its grid the one of index `grid`,
    /// under the timeouts of the file's own requests; None where it has none
    async fn file(&self, grid: usize, file: (&str, &str), tile: TileId) -> Result<Option<Vec<f32>>, FetchFailure> {
        let Some(file_grid) = self.relief.file_grids.get(grid) else {
            return Err(FetchFailure::Final(
                format!("the relief: no grid {grid} given with it").into(),
            ));
        };

        self.ask_host(file.0, false, async |request| {
            file_grid.heights(file, tile, request).await
        })
        .await
    }
}

#[cfg(all(test, feature = "native"))]
mod tests {
    use super::*;
    use crate::relief::composed::{Extent, TerrainMode};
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
                decoders: &"",
            };
            let got = relief.altitudes(TileId::new(6, x, 22), &request).await;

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
