//! The downloads of a raster source, through its host (`host::Host`): images fetched, then decoded by the
//! `ImageDecode` port, tiles drawn by the application's loader; a relief's altitudes as its source reads them
//! (`isard_layers::relief::source`), downloaded here

use super::Relief;
use super::blank::Blank;
use super::sources::SourceImages;
use crate::host::{self, Abort, DecodedImage, Decoders, DrawsTiles, Fetch, Host, TileLoader, TileRequest};
use isard_layers::relief::SIDE;
use isard_layers::relief::altitudes::{mark_no_data, to_ellipsoid};
use isard_layers::relief::source::Downloads;
use isard_layers::xyz::reprojection::Plan;
use isard_map::camera::tiles::TileId;
use std::cell::Cell;
use std::rc::Rc;

/// The content of an arrived tile
pub enum Pixels {
    /// A decoded image, not premultiplied
    Image(host::Image),
    /// The mosaic of another grid's images a tile is drawn from
    Mosaic(host::Mosaic<host::Image>),
    /// 256 × 256 altitudes, rows from the north
    Heights(Vec<f32>),
    /// Nothing: a tile the layer's mask leaves out, never fetched
    Empty,
}

impl Pixels {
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
pub struct Attempt<'a> {
    pub tile: TileId,
    /// Its URL (`data::tile_url`), unless the application's loader draws it
    pub url: &'a str,
    pub loader: Option<&'a TileLoader>,
    /// A tile of another grid: its plan, or nothing there (`RasterOptions::grid`)
    pub grid: GridTile<'a>,
    /// Altitudes rather than an image: the relief's source, its altitudes raised by the geoid height or not, and the
    /// no-data under which they are none
    pub relief: Option<(&'a Relief, bool, f32)>,
    /// Side of an image (pixels) and the source's blank tiles
    pub image: (u32, &'a Blank),
    /// What reads an image's edges off the page's main thread, for a source padded with white (`Blank::reads_edges`)
    pub decoders: &'a Decoders,
    pub abort: &'a Abort,
    /// Set once its server answered (the application's loader: at once)
    pub responded: &'a Cell<bool>,
    /// Past the HTTP cache: a retry, or a tile that failed before (the cache may hold the error)
    pub reload: bool,
    /// Asked first: a tile of the screen's center
    pub urgent: bool,
}

/// A tile in its source's grid (`RasterOptions::grid`)
#[derive(Clone, Copy)]
pub enum GridTile<'a> {
    /// A Web Mercator tile of the source itself
    Mercator,
    /// A tile of another grid, drawn from the source tiles of its plan, through its grid's images
    Planned(&'a Plan, &'a SourceImages),
    /// A tile of a file whose grid is read with its first tile (a COG at this URL)
    File(&'a super::FileGrid, &'a str),
    /// A tile of another grid where the source has nothing
    Outside,
}

/// One attempt at a tile
pub async fn attempt(attempt: &Attempt<'_>) -> Result<Pixels, Fetch> {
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
            let template = isard_layers::xyz::cog::template(url);
            let plan = grid.plan(&template, attempt.tile, size).ok_or(Fetch::Missing)?;

            return mosaic(&plan, &grid.sources, &blank.tiles, &request())
                .await
                .map(Pixels::Mosaic);
        }
        GridTile::Outside => return Err(Fetch::Missing),
    }

    if let Some(loader) = attempt.loader {
        return Ok(match loader.image(attempt.tile, size, attempt.abort).await? {
            host::Drawn::Image(image) => Pixels::Image(image),
            host::Drawn::Mosaic(mosaic) => Pixels::Mosaic(mosaic),
        });
    }

    let z = attempt.tile.z;
    let encoded = host::Platform::fetch_encoded_image(&request(), &blank.tiles).await?;
    let edges = blank.reads_edges(z).then_some(attempt.decoders);
    let (image, edges) = host::Platform::decode_image(encoded, size, edges, attempt.abort).await?;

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
pub async fn mosaic(
    plan: &Plan,
    sources: &SourceImages,
    blank: &Rc<[(u32, u64)]>,
    request: &TileRequest<'_>,
) -> Result<host::Mosaic<host::Image>, Fetch> {
    request.responded.set(true);
    let decoded = futures_util::future::join_all(plan.sources.iter().map(|source| {
        let size = (source.w.round() as u32, source.h.round() as u32);

        sources.image(&source.url, size, blank, request)
    }))
    .await;
    let mut mosaic = host::Mosaic {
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
struct HostDownloads<'a> {
    attempt: &'a Attempt<'a>,
    relief: &'a Relief,
}

impl HostDownloads<'_> {
    /// The abort of a download: the attempt's, unless several tiles wait for it
    fn abort(&self, shared: bool) -> host::Abort {
        shared
            .then(<host::Abort as host::Aborts>::start)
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

impl Downloads for HostDownloads<'_> {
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

        Self::found(host::Platform::fetch_bytes(&request).await)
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
        let Some(encoded) = Self::found(host::Platform::fetch_encoded_image(&request, &[]).await)? else {
            return Ok(None);
        };

        host::Platform::decode_pixels(encoded, SIDE as u32, self.attempt.decoders, &abort)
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
        host::Platform::warn(&format!("isard: the relief: {why}"));
        Fetch::Transient
    }
}
