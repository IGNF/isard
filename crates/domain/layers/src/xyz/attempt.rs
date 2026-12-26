//! One attempt at a raster's tile, through its host (`host::RasterHost`): an image fetched, then decoded by the
//! `ImageDecode` port, a tile drawn by the application's loader, a tile of another grid as the mosaic of its source
//! images; a relief's altitudes as its source reads them (`crate::relief::source`), downloaded here. Where
//! `super::download` is a tile's bytes through the `Fetch` port for the layers that decode them themselves, this is
//! a raster's tile ready for its pool, its image kept where the host holds it.

use super::blank::Blank;
use super::file_grid::FileGrid;
use super::host::{Aborts, DecodedImage, DrawsTiles, Fetch, Mosaic, RasterHost, TileRequest};
use super::reprojection::Plan;
use super::source_images::SourceImages;
use crate::relief::altitudes::{mark_no_data, to_ellipsoid};
use crate::relief::source::Downloads;
use isard_map::camera::tiles::TileId;
use isard_map::ground::kept::SIDE;
use std::cell::Cell;
use std::rc::Rc;

/// A relief's source (`crate::relief::source`) and the application's loaders it reads some sources with (a COG)
pub struct Relief<H: RasterHost> {
    /// Its options, as given (their exaggeration aside)
    pub options: crate::relief::presets::TerrainOptions,
    /// Where its altitudes come from
    pub source: Rc<crate::relief::source::ReliefSource>,
    /// The application's loaders, by the index its options give them
    pub loaders: Rc<[H::TileLoader]>,
    /// The grids of its COGs, each read with its first tile, by the index its options give them
    pub cogs: Rc<[Rc<FileGrid<H>>]>,
    /// The credits of its models
    pub credits: Vec<String>,
}

impl<H: RasterHost> Clone for Relief<H> {
    fn clone(&self) -> Self {
        Self {
            options: self.options.clone(),
            source: Rc::clone(&self.source),
            loaders: Rc::clone(&self.loaders),
            cogs: Rc::clone(&self.cogs),
            credits: self.credits.clone(),
        }
    }
}

/// The content of an arrived tile
pub enum Pixels<H: RasterHost> {
    /// A decoded image, not premultiplied
    Image(H::Image),
    /// The mosaic of another grid's images a tile is drawn from
    Mosaic(Mosaic<H::Image>),
    /// 256 × 256 altitudes, rows from the north
    Heights(Vec<f32>),
    /// Nothing: a tile the layer's mask leaves out, never fetched
    Empty,
}

impl<H: RasterHost> Pixels<H> {
    /// Frees the decoded image (outside the wasm heap in a browser)
    pub fn close(&self) {
        match self {
            Self::Image(image) => DecodedImage::close(image),
            // Its images closed as it is dropped, unless its grid keeps them (`host::SourceImage`)
            Self::Mosaic(_) | Self::Heights(_) | Self::Empty => {}
        }
    }
}

/// What a tile's attempt asks for
pub struct Attempt<'a, H: RasterHost> {
    /// The tile
    pub tile: TileId,
    /// Its URL (`super::template::tile_url`), unless the application's loader draws it
    pub url: &'a str,
    /// The application's loader, drawing it in place of a download
    pub loader: Option<&'a H::TileLoader>,
    /// A tile of another grid: its plan, or nothing there (`RasterOptions::grid`)
    pub grid: GridTile<'a, H>,
    /// Altitudes rather than an image: the relief's source, its altitudes raised by the geoid height or not, and the
    /// no-data under which they are none
    pub relief: Option<(&'a Relief<H>, bool, f32)>,
    /// Side of an image (pixels) and the source's blank tiles
    pub image: (u32, &'a Blank),
    /// What reads an image's edges off the page's main thread, for a source padded with white (`Blank::reads_edges`)
    pub decoders: &'a H::Decoders,
    /// Its request's abort
    pub abort: &'a H::Abort,
    /// Set once its server answered (the application's loader: at once)
    pub responded: &'a Cell<bool>,
    /// Past the HTTP cache: a retry, or a tile that failed before (the cache may hold the error)
    pub reload: bool,
    /// Asked first: a tile of the screen's center
    pub urgent: bool,
}

/// A tile in its source's grid (`RasterOptions::grid`)
pub enum GridTile<'a, H: RasterHost> {
    /// A Web Mercator tile of the source itself
    Mercator,
    /// A tile of another grid, drawn from the source tiles of its plan, through its grid's images
    Planned(&'a Plan, &'a SourceImages<H>),
    /// A tile of a file whose grid is read with its first tile (a COG at this URL)
    File(&'a FileGrid<H>, &'a str),
    /// A tile of another grid where the source has nothing
    Outside,
}

/// One attempt at a tile
///
/// # Errors
///
/// No tile there (`Fetch::Missing`), a failure worth a retry, or a server asking for fewer requests
pub async fn attempt<H: RasterHost>(attempt: &Attempt<'_, H>) -> Result<Pixels<H>, Fetch> {
    let (size, blank) = attempt.image;
    let request = || TileRequest {
        url: attempt.url,
        abort: attempt.abort,
        responded: attempt.responded,
        reload: attempt.reload,
        urgent: attempt.urgent,
    };

    if let Some((relief, geoid, no_data)) = attempt.relief {
        let downloads = HostDownloads { attempt, relief };
        let heights = relief.source.altitudes(attempt.tile, &downloads).await?;

        return heights
            .map(|heights| Pixels::Heights(prepared(heights, attempt.tile, (geoid, no_data))))
            .ok_or(Fetch::Missing);
    }

    match attempt.grid {
        GridTile::Mercator => {}
        GridTile::Planned(plan, sources) => {
            return mosaic(plan, sources, &blank.tiles, &request())
                .await
                .map(Pixels::Mosaic);
        }
        GridTile::File(file, url) => {
            let grid = file.grid(url).await?;
            let template = super::cog::template(url);
            let plan = grid.plan(&template, attempt.tile, size).ok_or(Fetch::Missing)?;

            return mosaic(&plan, &grid.sources, &blank.tiles, &request())
                .await
                .map(Pixels::Mosaic);
        }
        GridTile::Outside => return Err(Fetch::Missing),
    }

    if let Some(loader) = attempt.loader {
        return loader.image(attempt.tile, size, attempt.abort).await.map(Pixels::Image);
    }

    let z = attempt.tile.z;
    let encoded = H::fetch_encoded_image(&request(), &blank.tiles).await?;
    let edges = blank.reads_edges(z).then_some(attempt.decoders);
    let (image, edges) = H::decode_image(encoded, size, edges, attempt.abort).await?;

    // Partly blank (an orthophoto's border crosses it): its ancestor stands in for all of it
    if edges.is_some_and(|edges| blank.padded(z, &edges, size as usize)) {
        image.close();
        return Err(Fetch::Missing);
    }

    Ok(Pixels::Image(image))
}

/// The source tiles of a plan (a tile of another grid, a polar cap) as `request` asks, through its grid's `sources`
/// (each decoded at the size the plan gives it, a WMS may answer at another) and placed as it says; those missing
/// left out, none found: nothing here. The source downloads keep their own timeouts: the tile's answer timeout is
/// theirs
///
/// # Errors
///
/// `Fetch::Missing` when none of its source tiles is found, else the failure of one of them
pub async fn mosaic<H: RasterHost>(
    plan: &Plan,
    sources: &SourceImages<H>,
    blank: &Rc<[(u32, u64)]>,
    request: &TileRequest<'_, H::Abort>,
) -> Result<Mosaic<H::Image>, Fetch> {
    request.responded.set(true);
    let decoded = futures_util::future::join_all(plan.sources.iter().map(|source| {
        let size = (source.w.round() as u32, source.h.round() as u32);

        sources.image(&source.url, size, blank, request)
    }))
    .await;
    let mut mosaic = Mosaic {
        sources: Vec::with_capacity(decoded.len()),
        size: (plan.width as u32, plan.height as u32),
        mesh: plan.mesh.clone(),
    };

    for (image, source) in decoded.into_iter().zip(&plan.sources) {
        match image {
            // Whole pixels of the mosaic: the plan places its tiles there
            Ok(image) => mosaic.sources.push((image, (source.x as u32, source.y as u32))),
            Err(Fetch::Missing) => {}
            Err(error) => return Err(error),
        }
    }
    if mosaic.sources.is_empty() {
        return Err(Fetch::Missing);
    }

    Ok(mosaic)
}

/// A tile's altitudes made ready: no-data (outside the coverage, under `no_data`) marked, filled at the upload
/// (`relief::fill_no_data`), raised by the geoid height when `geoid`
fn prepared(mut heights: Vec<f32>, tile: TileId, (geoid, no_data): (bool, f32)) -> Vec<f32> {
    mark_no_data(&mut heights, no_data);
    if geoid {
        to_ellipsoid(tile, &mut heights);
    }

    heights
}

/// What a relief's source downloads with: the host, with the attempt's abort, or a request of its own for what several
/// tiles wait for (a tile its finer ones are cut from, a DTED cell)
struct HostDownloads<'a, H: RasterHost> {
    attempt: &'a Attempt<'a, H>,
    relief: &'a Relief<H>,
}

impl<H: RasterHost> HostDownloads<'_, H> {
    /// The abort of a download: the attempt's, unless several tiles wait for it
    fn abort(&self, shared: bool) -> H::Abort {
        shared
            .then(<H::Abort as Aborts>::start)
            .flatten()
            .unwrap_or_else(|| self.attempt.abort.clone())
    }

    /// No tile there is none, the others are errors
    fn found<T>(answer: Result<T, Fetch>) -> Result<Option<T>, Fetch> {
        match answer {
            Ok(value) => Ok(Some(value)),
            Err(Fetch::Missing) => Ok(None),
            Err(error) => Err(error),
        }
    }
}

impl<H: RasterHost> Downloads for HostDownloads<'_, H> {
    type Error = Fetch;

    async fn bytes(&self, url: &str, shared: bool) -> Result<Option<Vec<u8>>, Fetch> {
        let abort = self.abort(shared);
        let request = TileRequest {
            url,
            abort: &abort,
            responded: self.attempt.responded,
            reload: self.attempt.reload,
            urgent: self.attempt.urgent,
        };

        Self::found(H::fetch_bytes(&request).await)
    }

    async fn pixels(&self, url: &str, shared: bool) -> Result<Option<Vec<u8>>, Fetch> {
        let abort = self.abort(shared);
        let request = TileRequest {
            url,
            abort: &abort,
            responded: self.attempt.responded,
            reload: self.attempt.reload,
            urgent: self.attempt.urgent,
        };
        let Some(encoded) = Self::found(H::fetch_encoded_image(&request, &[]).await)? else {
            return Ok(None);
        };

        H::decode_pixels(encoded, SIDE as u32, self.attempt.decoders, &abort)
            .await
            .map(Some)
    }

    async fn loader(&self, loader: usize, tile: TileId, shared: bool) -> Result<Option<Vec<f32>>, Fetch> {
        let Some(loader) = self.relief.loaders.get(loader) else {
            return Err(self.unreadable(format!("no loader {loader} given with the relief")));
        };

        Self::found(loader.heights(tile, &self.abort(shared)).await)
    }

    async fn cog(&self, cog: usize, url: &str, tile: TileId, shared: bool) -> Result<Option<Vec<f32>>, Fetch> {
        let Some(grid) = self.relief.cogs.get(cog) else {
            return Err(self.unreadable(format!("no COG {cog} given with the relief")));
        };
        let abort = self.abort(shared);
        let request = TileRequest {
            url,
            abort: &abort,
            responded: self.attempt.responded,
            reload: self.attempt.reload,
            urgent: self.attempt.urgent,
        };

        Self::found(grid.heights(url, tile, &request).await)
    }

    fn unreadable(&self, why: String) -> Fetch {
        H::warn(&format!("isard: the relief: {why}"));
        Fetch::Transient
    }
}
