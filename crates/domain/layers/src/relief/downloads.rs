//! The relief as its raster layer loads it (`Relief`, an `AltitudeSource` of `crate::xyz`): each tile's altitudes read by
//! the relief's source (`super::source`), what that source downloads fetched and decoded by the raster's host, then its
//! no-data marked and the geoid height added.

use super::altitudes::{fill_no_data, mark_no_data, no_data, to_ellipsoid};
use super::presets::TerrainOptions;
use super::source::{Downloads, ReliefSource};
use crate::xyz::attempt::AltitudeSource;
use crate::xyz::file_grid::FileGrid;
use crate::xyz::host::{Aborts, DrawsTiles, FetchFailure, RasterHost, TileRequest};
use isard_geodesy::body::Body;
use isard_map::camera::tiles::TileId;
use isard_map::ground::kept::SIDE;
use std::rc::Rc;

/// A relief: its source (`super::source`) and the application's loaders it reads some sources with (a COG)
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
    /// The grids of its COGs, each read with its first tile, by the index its options give them
    pub cogs: Vec<Rc<FileGrid<H>>>,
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

/// What a relief's source downloads with: the host, with the attempt's abort, or a request of its own for what several
/// tiles wait for (a tile its finer ones are cut from, a DTED cell)
struct HostDownloads<'a, H: RasterHost> {
    relief: &'a Relief<H>,
    request: &'a TileRequest<'a, H::Abort>,
    decoders: &'a H::Decoders,
}

impl<H: RasterHost> HostDownloads<'_, H> {
    /// The abort of a download: the attempt's, unless several tiles wait for it
    fn abort(&self, shared: bool) -> H::Abort {
        shared
            .then(<H::Abort as Aborts>::start)
            .flatten()
            .unwrap_or_else(|| self.request.abort.clone())
    }

    /// No tile there is none, the others are errors
    fn found<T>(answer: Result<T, FetchFailure>) -> Result<Option<T>, FetchFailure> {
        match answer {
            Ok(value) => Ok(Some(value)),
            Err(FetchFailure::Missing) => Ok(None),
            Err(error) => Err(error),
        }
    }
}

impl<H: RasterHost> Downloads for HostDownloads<'_, H> {
    type Error = FetchFailure;

    async fn bytes(&self, url: &str, shared: bool) -> Result<Option<Vec<u8>>, FetchFailure> {
        let abort = self.abort(shared);
        let request = TileRequest {
            url,
            abort: &abort,
            ..*self.request
        };

        Self::found(H::fetch_bytes(&request).await)
    }

    async fn pixels(&self, url: &str, shared: bool) -> Result<Option<Vec<u8>>, FetchFailure> {
        let abort = self.abort(shared);
        let request = TileRequest {
            url,
            abort: &abort,
            ..*self.request
        };
        let Some(encoded) = Self::found(H::fetch_encoded_image(&request, &[]).await)? else {
            return Ok(None);
        };

        H::decode_pixels(encoded, SIDE as u32, self.decoders, &abort)
            .await
            .map(Some)
    }

    async fn loader(&self, loader: usize, tile: TileId, shared: bool) -> Result<Option<Vec<f32>>, FetchFailure> {
        let Some(loader) = self.relief.loaders.get(loader) else {
            return Err(self.unreadable(format!("no loader {loader} given with the relief")));
        };

        Self::found(loader.heights(tile, &self.abort(shared)).await)
    }

    async fn cog(&self, cog: usize, url: &str, tile: TileId, shared: bool) -> Result<Option<Vec<f32>>, FetchFailure> {
        let Some(grid) = self.relief.cogs.get(cog) else {
            return Err(self.unreadable(format!("no COG {cog} given with the relief")));
        };
        let abort = self.abort(shared);
        let request = TileRequest {
            url,
            abort: &abort,
            ..*self.request
        };

        Self::found(grid.heights(url, tile, &request).await)
    }

    fn unreadable(&self, why: String) -> FetchFailure {
        H::warn(&format!("isard: the relief: {why}"));
        FetchFailure::Transient
    }
}
