//! Where a relief's altitudes come from and how a tile of them is had: raw grids (`grid`), PNG tiles in an encoding
//! (`encodings`), a DTED cell read once (`dted`), the values of a file's tiles in its own grid (`xyz::file_grid`: a COG,
//! a `GeoPackage`'s elevations), the application's loader, or
//! several of these composed (`composed`). What is downloaded, and how, is the caller's (`Downloads`): the bytes at a
//! URL, a PNG decoded into pixels by the platform (`isard_system::ImageDecode`), the page's loader called.

use super::composed::{self, Coverage, Extent, Layer, TerrainMode};
use super::dted::{self, Cell};
use super::encodings::{self, Encoding};
use super::{altitudes, grid};
use crate::tile_template::tile_url;
use crate::xyz::host::FetchFailure;
use crate::xyz::kept::Kept;
use isard_geodesy::body::Body;
use isard_map::camera::tiles::TileId;
use isard_system::FetchError;
use std::rc::Rc;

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

/// What the relief's tiles are downloaded with: the engine's host
pub trait Downloads {
    /// The tile asked for now waits for a value several tiles share, whose download has timeouts of its own
    fn waits_for_shared(&self);

    /// The body at `url`; None where there is nothing (204, 404, 410). `shared`: several tiles wait for it, so it is
    /// not cancelled with the tile that asked first, and has timeouts of its own
    fn bytes(&self, url: &str, shared: bool) -> impl Future<Output = Result<Option<Vec<u8>>, FetchFailure>>;

    /// The image at `url` decoded into `SIDE` × `SIDE` RGBA pixels, straight alpha, its colors as they are (another
    /// size resized to the nearest pixel); None where there is nothing
    fn pixels(&self, url: &str, shared: bool) -> impl Future<Output = Result<Option<Vec<u8>>, FetchFailure>>;

    /// Tile `tile` from the page's loader `loader`; None where it has none
    fn loader(
        &self,
        loader: usize,
        tile: TileId,
        shared: bool,
    ) -> impl Future<Output = Result<Option<Vec<f32>>, FetchFailure>>;

    /// Tile `tile` from the values of `file` (its URL, the template of its tiles), its grid the one of index `grid`,
    /// under the timeouts of the file's own requests; None where it has none
    fn file(
        &self,
        grid: usize,
        file: (&str, &str),
        tile: TileId,
    ) -> impl Future<Output = Result<Option<Vec<f32>>, FetchFailure>>;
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
    pub async fn altitudes<D: Downloads>(&self, tile: TileId, downloads: &D) -> Result<Option<Vec<f32>>, FetchFailure> {
        if !self.composed {
            return self.load(0, tile, false, downloads).await;
        }

        let below = f64::from(altitudes::no_data(&self.body));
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
    async fn cut_to_level<D: Downloads>(
        &self,
        k: usize,
        tile: TileId,
        downloads: &D,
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
    async fn load<D: Downloads>(
        &self,
        k: usize,
        tile: TileId,
        shared: bool,
        downloads: &D,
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
                            altitudes::mark_no_data(&mut heights, altitudes::no_data(&self.body));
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
