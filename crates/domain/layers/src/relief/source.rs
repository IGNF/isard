//! Where a relief's altitudes come from and how a tile of them is had: raw grids (`grid`), PNG tiles in an encoding
//! (`encodings`), a DTED cell read once (`dted`), a COG's values (`xyz::cog`), the application's loader, or
//! several of these composed (`composed`). What is downloaded, and how, is the caller's (`Downloads`): the bytes at a
//! URL, a PNG decoded into pixels by the platform (`isard_system::ImageDecode`), the page's loader called.

use super::composed::{self, Coverage, Extent, Layer, TerrainMode};
use super::dted::{self, Cell};
use super::encodings::{self, Encoding};
use super::{altitudes, grid};
use crate::xyz::template::tile_url;
use isard_geodesy::body::Body;
use isard_map::camera::tiles::TileId;
use isard_map::ground::pyramid::{RASTER_PIXELS, XyzSource};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::task::{Poll, Waker};

/// An elevation tile is refined once it covers more than this on screen (CSS pixels): eight times an image's, three
/// levels coarser, as a 16 × 16 mesh of a tile shows no more of the relief than that
pub const REFINE_PIXELS: f64 = RASTER_PIXELS * 8.0;

/// The relief's tiles as the graphic engine streams them (`isard_graphic_engine::streaming`): those of its `levels`
/// (first and deepest, `terrain_levels`), three levels coarser than an image's at the same view
#[must_use]
pub fn tiles((first_level, deepest): (u8, u8)) -> XyzSource {
    XyzSource {
        first_level,
        deepest,
        refine_pixels: REFINE_PIXELS,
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
    /// The values of the Cloud-Optimized `GeoTIFF` at this URL, its grid the one of this index among those given
    /// with the relief (`xyz::cog`)
    Cog(usize, String),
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
    /// Why a download failed
    type Error;

    /// The body at `url`; None where there is nothing (204, 404, 410). `shared`: several tiles wait for it, so it is
    /// not cancelled with the tile that asked first
    fn bytes(&self, url: &str, shared: bool) -> impl Future<Output = Result<Option<Vec<u8>>, Self::Error>>;

    /// The image at `url` decoded into `SIDE` × `SIDE` RGBA pixels, straight alpha, its colors as they are (another
    /// size resized to the nearest pixel); None where there is nothing
    fn pixels(&self, url: &str, shared: bool) -> impl Future<Output = Result<Option<Vec<u8>>, Self::Error>>;

    /// Tile `tile` from the page's loader `loader`; None where it has none
    fn loader(
        &self,
        loader: usize,
        tile: TileId,
        shared: bool,
    ) -> impl Future<Output = Result<Option<Vec<f32>>, Self::Error>>;

    /// Tile `tile` from the values of the COG at `url`, its grid the one of index `cog`; None where it has none
    fn cog(
        &self,
        cog: usize,
        url: &str,
        tile: TileId,
        shared: bool,
    ) -> impl Future<Output = Result<Option<Vec<f32>>, Self::Error>>;

    /// The error of a body that is not what it should be (a grid, a DTED cell)
    fn unreadable(&self, why: String) -> Self::Error;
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
    kept: Kept<(usize, u32, u32), Option<SharedTile>>,
    /// The DTED cells read, by source
    cells: Kept<usize, Rc<Cell>>,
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
    pub async fn altitudes<D: Downloads>(&self, tile: TileId, downloads: &D) -> Result<Option<Vec<f32>>, D::Error> {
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
    ) -> Result<Option<Rc<[f32]>>, D::Error> {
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
        let grid = self
            .kept
            .get((k, ancestor.x, ancestor.y), || async {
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
    ) -> Result<Option<Vec<f32>>, D::Error> {
        let at = |template: &str| tile_url(template, (tile.z, tile.x, tile.y), &self.body);

        match &self.sources[k].altitudes {
            Altitudes::Grid(url) => match downloads.bytes(&at(url), shared).await? {
                Some(bytes) => grid::read(&bytes)
                    .map(Some)
                    .map_err(|e| downloads.unreadable(e.to_string())),
                None => Ok(None),
            },
            Altitudes::Encoded { url, encoding, floor } => Ok(downloads
                .pixels(&at(url), shared)
                .await?
                .map(|rgba| encodings::altitudes(&rgba, *encoding, *floor))),
            Altitudes::Dted(url) => {
                let cell = self
                    .cells
                    .get(k, || async {
                        let Some(bytes) = downloads.bytes(url, true).await? else {
                            return Err(downloads.unreadable(format!("DTED {url}: no file there")));
                        };

                        dted::parse(&bytes)
                            .map(Rc::new)
                            .map_err(|e| downloads.unreadable(format!("DTED {url}: {e}")))
                    })
                    .await?;

                Ok(cell.tile(tile))
            }
            Altitudes::Loader(loader) => downloads.loader(*loader, tile, shared).await,
            Altitudes::Cog(cog, url) => downloads.cog(*cog, url, tile, shared).await,
            Altitudes::Height(_) => Ok(None),
        }
    }
}

/// Values made once per key and kept, the oldest forgotten past their number; one asked for while it is being made is
/// waited for rather than made again, and one that failed is made again by the next to ask
struct Kept<K, V> {
    entries: RefCell<VecDeque<(K, Entry<V>)>>,
    most: usize,
}

/// A value kept, or being made and who waits for it
enum Entry<V> {
    Making(Vec<Waker>),
    Made(V),
}

impl<K: PartialEq + Copy, V: Clone> Kept<K, V> {
    const fn new(most: usize) -> Self {
        Self {
            entries: RefCell::new(VecDeque::new()),
            most,
        }
    }

    /// The value of `key`, made by `make` unless it is kept or being made (waited for then)
    async fn get<E, F: Future<Output = Result<V, E>>>(&self, key: K, make: impl FnOnce() -> F) -> Result<V, E> {
        // Kept, or being made elsewhere: waited for until it is made, or forgotten (it failed: made here then)
        let kept = std::future::poll_fn(|context| {
            let mut entries = self.entries.borrow_mut();

            match entries.iter_mut().find(|(k, _)| *k == key) {
                Some((_, Entry::Made(value))) => Poll::Ready(Some(value.clone())),
                Some((_, Entry::Making(waiting))) => {
                    waiting.push(context.waker().clone());
                    Poll::Pending
                }
                None => {
                    entries.push_back((key, Entry::Making(Vec::new())));
                    Poll::Ready(None)
                }
            }
        })
        .await;

        if let Some(value) = kept {
            return Ok(value);
        }

        // Made here: those waiting are woken however it ends, even if this task is dropped before
        let mut making = Making {
            kept: self,
            key,
            made: None,
        };
        let result = make().await;

        if let Ok(value) = &result {
            making.made = Some(value.clone());
        }

        result
    }
}

/// A value being made: on drop, kept if made, else forgotten, and those waiting for it woken
struct Making<'a, K: PartialEq + Copy, V> {
    kept: &'a Kept<K, V>,
    key: K,
    made: Option<V>,
}

impl<K: PartialEq + Copy, V> Drop for Making<'_, K, V> {
    fn drop(&mut self) {
        let mut entries = self.kept.entries.borrow_mut();
        let Some(at) = entries.iter().position(|(k, _)| *k == self.key) else {
            return;
        };
        let waiting = match self.made.take() {
            Some(value) => std::mem::replace(&mut entries[at].1, Entry::Made(value)),
            None => entries.remove(at).map_or(Entry::Making(Vec::new()), |(_, entry)| entry),
        };

        // The oldest made forgotten; never one being made, whose maker wakes those waiting for it
        while entries.len() > self.kept.most
            && let Some(oldest) = entries.iter().position(|(_, entry)| matches!(entry, Entry::Made(_)))
        {
            entries.remove(oldest);
        }
        drop(entries);
        if let Entry::Making(waiting) = waiting {
            waiting.into_iter().for_each(Waker::wake);
        }
    }
}
