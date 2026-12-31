//! One attempt at a raster's tile, through its host (`host::RasterHost`): an image fetched, then decoded by the
//! `ImageDecode` port, a tile drawn by the application's loader, a tile of another grid as the mosaic of its source
//! images, altitudes as their source gives them (`AltitudeSource`). Where
//! `super::download` is a tile's bytes through the `Fetch` port for the layers that decode them themselves, this is
//! a raster's tile ready for its pool, its image kept where the host holds it.

use super::blank::Blank;
use super::file_grid::FileGrid;
use super::host::{DecodedImage, DrawsTiles, FetchFailure, Mosaic, RasterHost, TileRequest};
use super::reprojection::Plan;
use super::source_images::SourceImages;
use isard_map::camera::tiles::TileId;
use std::cell::Cell;
use std::rc::Rc;

/// Where a raster whose tiles are altitudes takes them from, in place of images (the relief, `crate::relief::downloads`)
pub trait AltitudeSource<H: RasterHost>: Clone + 'static {
    /// The altitudes of `tile` made ready for its pool (256 × 256, rows from the north, NaN where there is none),
    /// downloaded as `request` asks (its URL aside: the source has its own); None where there is no tile
    ///
    /// # Errors
    ///
    /// A failure worth a retry, a server asking for fewer requests, or a failure for good
    fn altitudes(
        &self,
        tile: TileId,
        request: &TileRequest<'_, H::Abort>,
        decoders: &H::Decoders,
    ) -> impl Future<Output = Result<Option<Vec<f32>>, FetchFailure>>;

    /// Fills the altitudes a tile has none for, as it enters the pool; `ancestor`: its nearest ancestor loaded and the
    /// coarse copy of its altitudes
    fn fill(&self, heights: &mut [f32], tile: TileId, ancestor: Option<(TileId, &[f32])>);

    /// Whether its altitudes, above the sea, are raised by the geoid's height (`isard_map::ground::Relief`)
    fn raised_by_geoid(&self) -> bool;
}

/// The altitudes of a raster of images: none, and no value of this type
#[derive(Clone, Copy)]
pub enum ImagesOnly {}

impl<H: RasterHost> AltitudeSource<H> for ImagesOnly {
    #[expect(clippy::unused_async_trait_impl, reason = "no value to call it on")]
    async fn altitudes(
        &self,
        _: TileId,
        _: &TileRequest<'_, H::Abort>,
        _: &H::Decoders,
    ) -> Result<Option<Vec<f32>>, FetchFailure> {
        match *self {}
    }

    fn fill(&self, _: &mut [f32], _: TileId, _: Option<(TileId, &[f32])>) {
        match *self {}
    }

    fn raised_by_geoid(&self) -> bool {
        match *self {}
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
pub struct Attempt<'a, H: RasterHost, A: AltitudeSource<H>> {
    /// The tile
    pub tile: TileId,
    /// Its URL (`crate::tile_template::tile_url`), unless the application's loader draws it
    pub url: &'a str,
    /// The application's loader, drawing it in place of a download
    pub loader: Option<&'a H::TileLoader>,
    /// A tile of another grid: its plan, or nothing there (`RasterOptions::grid`)
    pub grid: GridTile<'a, H>,
    /// Altitudes rather than an image: where they come from
    pub relief: Option<&'a A>,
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
/// No tile there (`FetchFailure::Missing`), a failure worth a retry, a server asking for fewer requests, or a failure
/// for good
pub async fn attempt<H: RasterHost, A: AltitudeSource<H>>(
    attempt: &Attempt<'_, H, A>,
) -> Result<Pixels<H>, FetchFailure> {
    let (size, blank) = attempt.image;
    let request = || TileRequest {
        url: attempt.url,
        abort: attempt.abort,
        responded: attempt.responded,
        reload: attempt.reload,
        urgent: attempt.urgent,
    };

    if let Some(relief) = attempt.relief {
        return relief
            .altitudes(attempt.tile, &request(), attempt.decoders)
            .await?
            .map(Pixels::Heights)
            .ok_or(FetchFailure::Missing);
    }

    match attempt.grid {
        GridTile::Mercator => {}
        GridTile::Planned(plan, sources) => {
            return mosaic(plan, sources, &blank.tiles, &request())
                .await
                .map(Pixels::Mosaic);
        }
        GridTile::File(file, url) => {
            // The timeouts are those of the file's requests, as a mosaic's
            attempt.responded.set(true);

            let grid = file.grid(url).await?;
            let template = super::cog::template(url);
            let plan = grid.plan(&template, attempt.tile, size).ok_or(FetchFailure::Missing)?;

            return mosaic(&plan, &grid.sources, &blank.tiles, &request())
                .await
                .map(Pixels::Mosaic);
        }
        GridTile::Outside => return Err(FetchFailure::Missing),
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
        return Err(FetchFailure::Missing);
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
/// `FetchFailure::Missing` when none of its source tiles is found, else the failure of one of them
pub async fn mosaic<H: RasterHost>(
    plan: &Plan,
    sources: &SourceImages<H>,
    blank: &Rc<[(u32, u64)]>,
    request: &TileRequest<'_, H::Abort>,
) -> Result<Mosaic<H::Image>, FetchFailure> {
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
            Err(FetchFailure::Missing) => {}
            Err(error) => return Err(error),
        }
    }
    if mosaic.sources.is_empty() {
        return Err(FetchFailure::Missing);
    }

    Ok(mosaic)
}
