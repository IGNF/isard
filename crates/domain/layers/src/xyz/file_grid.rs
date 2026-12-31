//! A raster's grid read from its file with its first tile: a Cloud-Optimized `GeoTIFF`'s levels are known once its
//! head is read (`super::cog`), those of a `GeoPackage`'s elevations once its tables are
//! (`super::archive::geopackage::elevations`), after the raster is added. The host opens it (the page's archives module
//! and its geodesy module in a browser, the engine's own readers natively); the tiles that wait share the one read.
//! A raster's tiles are then planned and drawn as another grid's (`super::grid::Grid`); a relief's altitudes are sampled
//! from the values of its source tiles.

use super::archive;
use super::archive::geopackage::elevations::ElevationTile;
use super::cog::{self, CogTile, TileValues};
use super::grid::Grid;
use super::host::{FetchFailure, RasterHost, TileRequest, with_timeouts};
use super::kept::Kept;
use futures_util::future::LocalBoxFuture;
use isard_map::camera::tiles::TileId;
use isard_map::ground::kept::SIDE;
use isard_system::{Fetch, FetchError, IntoBytes, Priority};
use std::rc::Rc;

/// Opens the grid of the file at a URL (`host::GivesGrid`), each of its requests under timeouts of its own
pub type Open<H> = Box<dyn Fn(&str) -> LocalBoxFuture<'static, Result<Rc<Grid<H>>, FetchFailure>>>;

/// The grid of a raster's file, read with its first tile
pub struct FileGrid<H: RasterHost> {
    open: Open<H>,
    /// The grid of the last file asked for, by its URL (a raster of a series in time changes file)
    opened: Kept<String, Rc<Grid<H>>, FetchFailure>,
}

impl<H: RasterHost> FileGrid<H> {
    /// A grid `open` reads from the file at a URL
    #[must_use]
    pub fn new(open: Open<H>) -> Self {
        Self {
            open,
            opened: Kept::new(1),
        }
    }

    /// The grid of the file at `url`, read once, unless it failed for a reason that may pass
    ///
    /// # Errors
    ///
    /// The file could not be read
    pub async fn grid(&self, url: &str) -> Result<Rc<Grid<H>>, FetchFailure> {
        self.opened.get(url.to_owned(), (self.open)(url)).await
    }

    /// The altitudes of Web Mercator tile `tile` (`SIDE` × `SIDE`, rows from the north) from the values of the file at
    /// `url`, whose tiles are named by `template`: the source tiles of its plan, each decoded once while the grid keeps
    /// it, sampled through the plan's mesh; NaN where the file has no data
    ///
    /// # Errors
    ///
    /// `FetchFailure::Missing` where the file has nothing, else as its tiles fail
    pub async fn heights(
        &self,
        (url, template): (&str, &str),
        tile: TileId,
        request: &TileRequest<'_, H>,
    ) -> Result<Vec<f32>, FetchFailure> {
        // The timeouts are those of the file's requests
        request.responded.set(true);

        let grid = self.grid(url).await?;
        let plan = grid.plan(template, tile, SIDE as u32).ok_or(FetchFailure::Missing)?;
        let asked = (request.reload, request.urgent);
        let tiles = futures_util::future::join_all(plan.sources.iter().map(|source| {
            let url = source.url.clone();

            grid.values.get(
                (source.url.clone(), (0, 0)),
                values::<H>(url, request.decoders.clone(), asked),
            )
        }))
        .await;
        let mut found = Vec::with_capacity(tiles.len());

        for tile in tiles {
            match tile {
                Ok(values) => found.push(Some(values)),
                Err(FetchFailure::Missing) => found.push(None),
                Err(error) => return Err(error),
            }
        }

        let mosaic = cog::values_mosaic(&plan, &found);
        let heights = cog::resample_values(&mosaic, (plan.width as usize, plan.height as usize), &plan.mesh, SIDE);

        if heights.iter().all(|height| height.is_nan()) {
            return Err(FetchFailure::Missing);
        }

        Ok(heights)
    }
}

/// The values of the tile of a file at `url` (`cog://…`, `gpkg-elevations://…`), NaN where there is no data, and their
/// width and height; None where the file has none
///
/// # Errors
///
/// Not such a URL, the file or the tile could not be read, or its tiles are images rather than values
pub async fn tile_values<F: Fetch<Body: IntoBytes>>(
    fetch: &F,
    url: &str,
    priority: Priority,
) -> Result<Option<TileValues>, FetchError> {
    if let Some(tile) = ElevationTile::of_url(url) {
        return archive::geopackage_elevation_tile(fetch, &tile, priority).await;
    }

    let tile =
        CogTile::of_url(url).ok_or_else(|| FetchError::Unreadable("not the URL of a tile of values".to_owned()))?;
    let values = cog::values(fetch, &tile, priority).await?;

    Ok(values.map(|(values, size)| (Rc::from(values), size)))
}

/// The values of the source tile at `url` (`tile_values`), under a tile's timeouts: the download is the tiles' that wait
/// for it, read by the page's `decoders`; `asked`: whether past the HTTP cache, whether first
async fn values<H: RasterHost>(
    url: String,
    decoders: H::Decoders,
    asked: (bool, bool),
) -> Result<TileValues, FetchFailure> {
    with_timeouts::<H, _>(&url, &decoders, asked, async |request| H::file_values(request).await).await
}
