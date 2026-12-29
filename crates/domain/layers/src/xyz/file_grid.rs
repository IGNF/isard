//! A raster's grid read from its file with its first tile: a Cloud-Optimized `GeoTIFF`'s levels are known once its
//! head is read (`super::cog`), after the raster is added. The host opens it (the page's archives module
//! and its geodesy module in a browser, the engine's own readers natively); the tiles that wait share the one read.
//! A raster's tiles are then planned and drawn as another grid's (`super::grid::Grid`); a relief's altitudes are sampled
//! from the values of its source tiles.

use super::cog;
use super::grid::Grid;
use super::host::{FetchFailure, RasterHost, TileRequest, with_timeouts};
use super::kept::Kept;
use futures_util::future::LocalBoxFuture;
use isard_map::camera::tiles::TileId;
use isard_map::ground::kept::SIDE;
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

    /// The altitudes of Web Mercator tile `tile` (`SIDE` × `SIDE`, rows from the north) from the values of the COG
    /// at `url`: the source tiles of its plan, each decoded once while the grid keeps it, sampled through the plan's
    /// mesh; NaN where the file has no data
    ///
    /// # Errors
    ///
    /// `FetchFailure::Missing` where the file has nothing, else as its tiles fail
    pub async fn heights(
        &self,
        url: &str,
        tile: TileId,
        request: &TileRequest<'_, H::Abort>,
    ) -> Result<Vec<f32>, FetchFailure> {
        // The timeouts are those of the file's requests
        request.responded.set(true);

        let grid = self.grid(url).await?;
        let plan = grid
            .plan(&cog::template(url), tile, SIDE as u32)
            .ok_or(FetchFailure::Missing)?;
        let (reload, urgent) = (request.reload, request.urgent);
        let tiles = futures_util::future::join_all(plan.sources.iter().map(|source| {
            let url = source.url.clone();

            grid.values
                .get((source.url.clone(), (0, 0)), values::<H>(url, reload, urgent))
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

/// The values of the source tile at `url` (`cog://…`), under a tile's timeouts: the download is the tiles' that wait
/// for it
async fn values<H: RasterHost>(url: String, reload: bool, urgent: bool) -> Result<cog::TileValues, FetchFailure> {
    with_timeouts::<H, _>(&url, reload, urgent, async |request| {
        let (values, size) = H::cog_values(request).await?;

        Ok((Rc::from(values), size))
    })
    .await
}
