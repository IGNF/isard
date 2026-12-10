//! The downloads of a raster source, through its host (`host::Host`): images fetched, then decoded by the
//! `ImageDecode` port, altitudes as raw floats, tiles and altitudes drawn by the application's loader

use super::blank::Blank;
use crate::host::{self, Abort, DecodedImage, Decoders, DrawsTiles, Fetch, Host, TileLoader, TileRequest};
use isard_layers::relief::altitudes::{apply_mask, mark_no_data, to_ellipsoid};
use isard_map::camera::tiles::TileId;
use std::cell::Cell;

/// The content of an arrived tile
pub enum Pixels {
    /// A decoded image, not premultiplied
    Image(host::Image),
    /// 256 × 256 altitudes, rows from the north
    Heights(Vec<f32>),
    /// Nothing: a tile the layer's mask leaves out, never fetched
    Empty,
}

impl Pixels {
    /// Frees the decoded image (outside the wasm heap in a browser)
    pub fn close(&self) {
        if let Self::Image(image) = self {
            DecodedImage::close(image);
        }
    }
}

/// What a tile's attempt asks for
pub struct Attempt<'a> {
    pub tile: TileId,
    /// Its URL (`data::tile_url`), unless the application's loader draws it
    pub url: &'a str,
    pub loader: Option<&'a TileLoader>,
    /// Altitudes rather than an image: raised by the geoid height or not, and the no-data under which they are none
    pub elevation: Option<(bool, f32)>,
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

    match (attempt.loader, attempt.elevation) {
        (Some(loader), Some(relief)) => {
            let heights = loader.heights(attempt.tile, attempt.abort).await?;

            Ok(Pixels::Heights(prepared(heights, None, attempt.tile, relief)))
        }
        (Some(loader), None) => loader.image(attempt.tile, size, attempt.abort).await.map(Pixels::Image),
        (None, Some(relief)) => {
            let (heights, mask) = host::Platform::fetch_heights(&request()).await?;

            Ok(Pixels::Heights(prepared(
                heights,
                mask.as_deref(),
                attempt.tile,
                relief,
            )))
        }
        (None, None) => {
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
    }
}

/// A tile's altitudes made ready: its mask applied, no-data (outside the coverage, under `no_data`) marked, filled at
/// the upload (`relief::fill_no_data`), raised by the geoid height when `geoid`
fn prepared(mut heights: Vec<f32>, mask: Option<&[u8]>, tile: TileId, (geoid, no_data): (bool, f32)) -> Vec<f32> {
    if let Some(mask) = mask {
        apply_mask(&mut heights, mask);
    }
    mark_no_data(&mut heights, no_data);
    if geoid {
        to_ellipsoid(tile, &mut heights);
    }

    heights
}
