//! The decoded source images of a raster of another grid (`super::Grid`), kept for the next tiles: neighbouring Web
//! Mercator tiles are drawn from the same source tiles, each downloaded and decoded once while it is kept, a download
//! shared by the tiles that wait for it. `OpenLayers`' reprojection keeps its source tiles in its tile cache the same way.

use super::{ANSWER_TIMEOUT_MS, BODY_TIMEOUT_MS, give_up_after};
use crate::host::{self, Abort, Aborts, Fetch, Host, Image, SourceImage, TileRequest};
use futures_util::FutureExt;
use futures_util::future::{LocalBoxFuture, Shared};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

/// Source images a raster of another grid keeps decoded (Lambert-93's are 256 × 256: 256 KB each, 24 MB in all), as
/// the page's worker kept before the engine planned these tiles: the 54 Web Mercator tiles of a 1920 × 1080 view of
/// `lambert93` (levels 9, 12, 15) are drawn from 70 source tiles, decoded 216 times without them
/// (`a_view_decodes_each_source_once`); the rest leaves room for the tiles a pan or a zoom adds
pub const SOURCE_IMAGES: usize = 96;

/// A source image as its tiles wait for it: decoded, or nothing there (`Fetch::Missing`, kept too)
pub type Decoded = Result<Rc<SourceImage<Image>>, Fetch>;

/// A source tile on its way or arrived, shared by the tiles that wait for it
type Loading<T> = Shared<LocalBoxFuture<'static, Result<T, Fetch>>>;

/// A source image's URL and the size it is decoded at (pixels)
type Key = (String, (u32, u32));

/// What a raster of another grid keeps of its source tiles (their images, a COG's values), the `SOURCE_IMAGES` last
/// used; released with the raster (its grid), so with the engine on a GPU loss
pub struct Kept<T: Clone> {
    /// Each one with the use it was last asked for at
    kept: RefCell<HashMap<Key, (Loading<T>, u64)>>,
    /// Uses so far, the last one's number
    uses: Cell<u64>,
}

impl<T: Clone> Default for Kept<T> {
    fn default() -> Self {
        Self {
            kept: RefCell::default(),
            uses: Cell::default(),
        }
    }
}

/// The source images of a raster of another grid
#[derive(Default)]
pub struct SourceImages {
    images: Kept<Rc<SourceImage<Image>>>,
    /// The colors of a COG of one sample (`RasterOptions.ramp`, else grey over its values)
    pub colors: Option<Rc<isard_layers::xyz::cog::Colors>>,
}

impl SourceImages {
    /// The source image at `url` decoded at `size`: the one kept, else downloaded with `request`'s `reload` and
    /// `urgent` (not its abort: the download is the tiles' that wait for it, under timeouts of its own). A failure is
    /// not kept: the retry of a tile downloads it again
    pub async fn image(
        &self,
        url: &str,
        size: (u32, u32),
        blank: &Rc<[(u32, u64)]>,
        request: &TileRequest<'_>,
    ) -> Decoded {
        let (url, blank, reload, urgent) = (url.to_owned(), Rc::clone(blank), request.reload, request.urgent);
        let colors = self.colors.clone();

        self.images
            .kept((url.clone(), size), move || {
                download(url, size, blank, colors, reload, urgent).boxed_local()
            })
            .await
    }
}

impl<T: Clone> Kept<T> {
    /// The source tile of `key` (its URL, and the size an image is decoded at) kept, else loaded by `load` and kept,
    /// the least recently used let go past `SOURCE_IMAGES`; its failure (other than `Fetch::Missing`) let go
    pub async fn kept(
        &self,
        key: Key,
        load: impl FnOnce() -> LocalBoxFuture<'static, Result<T, Fetch>>,
    ) -> Result<T, Fetch> {
        let use_number = self.uses.get() + 1;

        self.uses.set(use_number);
        let loading = {
            let mut kept = self.kept.borrow_mut();

            if let Some((loading, used)) = kept.get_mut(&key) {
                *used = use_number;
                loading.clone()
            } else {
                if kept.len() >= SOURCE_IMAGES
                    && let Some(oldest) = kept
                        .iter()
                        .min_by_key(|(_, (_, used))| *used)
                        .map(|(key, _)| key.clone())
                {
                    kept.remove(&oldest);
                }
                let loading = load().shared();

                kept.insert(key.clone(), (loading.clone(), use_number));
                loading
            }
        };
        let decoded = loading.clone().await;

        if matches!(decoded, Err(Fetch::Transient | Fetch::Throttled)) {
            let mut kept = self.kept.borrow_mut();

            if kept.get(&key).is_some_and(|(kept, _)| kept.ptr_eq(&loading)) {
                kept.remove(&key);
            }
        }

        decoded
    }
}

/// A source image downloaded and decoded at `size` (a COG's tile: its pixels within the file's image, colored by
/// `colors`), given up past a tile's timeouts
async fn download(
    url: String,
    size: (u32, u32),
    blank: Rc<[(u32, u64)]>,
    colors: Option<Rc<isard_layers::xyz::cog::Colors>>,
    reload: bool,
    urgent: bool,
) -> Decoded {
    with_timeouts(&url, reload, urgent, async |request| {
        let image = if isard_layers::xyz::cog::CogTile::of_url(request.url).is_some() {
            host::Platform::cog_image(request, colors.as_deref()).await?
        } else {
            let encoded = host::Platform::fetch_encoded_image(request, &blank).await?;

            host::Platform::decode_sized(encoded, size, request.abort).await?
        };

        Ok(Rc::new(SourceImage(image)))
    })
    .await
}

/// What `load` gives for a request of `url` of its own (not a tile's: several wait for it), given up past a tile's
/// timeouts
pub async fn with_timeouts<T>(
    url: &str,
    reload: bool,
    urgent: bool,
    load: impl AsyncFnOnce(&TileRequest<'_>) -> Result<T, Fetch>,
) -> Result<T, Fetch> {
    let abort = <Abort as Aborts>::start().ok_or(Fetch::Transient)?;
    let (responded, done, timed_out) = (Rc::default(), Rc::default(), Rc::default());

    give_up_after(ANSWER_TIMEOUT_MS, &abort, (Some(&responded), &done, &timed_out));
    give_up_after(BODY_TIMEOUT_MS, &abort, (None, &done, &timed_out));
    let request = TileRequest {
        url,
        abort: &abort,
        responded: &responded,
        reload,
        urgent,
    };
    let loaded = load(&request).await;

    done.set(true);

    loaded
}

#[cfg(test)]
mod tests {
    use super::Decoded;
    use crate::host::{Image, SourceImage};
    use crate::raster::Grid;
    use futures_util::FutureExt;
    use isard_layers::xyz::geoplateforme;
    use isard_map::camera::tiles::TileId;
    use std::cell::Cell;
    use std::pin::pin;
    use std::rc::Rc;
    use std::task::{Context, Poll, Waker};

    /// The `lambert93` example's grid (the Géoplateforme's plan IGN in Lambert-93)
    fn lambert93() -> (Grid, String) {
        let name = "2154_10cm_6_20";
        let template =
            geoplateforme::wmts_template("GEOGRAPHICALGRIDSYSTEMS.PLANIGNV2.L93", "image/jpeg", "normal", name);
        let set = geoplateforme::lambert93_grid(name, 6, 20);
        let crs = isard_geodesy::crs::Crs::from_epsg(2154).expect("Lambert-93 is built in");

        (
            Grid::new(set.matrices.iter().map(Into::into).collect(), set.bounds, Box::new(crs)),
            template,
        )
    }

    /// The source tiles the Web Mercator tiles of a 1920 × 1080 view over Paris at `z` ask for (each decoded once per
    /// tile without the grid's images), the distinct ones, and those decoded through the grid's images
    fn decodes(z: u8) -> (usize, usize, usize) {
        let (grid, template) = lambert93();
        let n = f64::from(1u32 << z);
        // Paris, 2.35° E 48.86° N, in tiles of `z`
        let (x, y) = (
            (2.35 + 180.0) / 360.0 * n,
            (1.0 - (48.86f64.to_radians().tan().asinh()) / std::f64::consts::PI) / 2.0 * n,
        );
        let (columns, rows) = (1920 / 256 + 1, 1080 / 256 + 1);
        let loads = Cell::new(0);
        let mut asked = 0;
        let mut distinct = std::collections::HashSet::new();

        for row in 0..=rows {
            for column in 0..=columns {
                let tile = TileId {
                    z,
                    x: (x as u32 + column).saturating_sub(columns / 2),
                    y: (y as u32 + row).saturating_sub(rows / 2),
                };
                let Some(plan) = grid.plan(&template, tile, 256) else {
                    continue;
                };

                for source in &plan.sources {
                    let load = || {
                        loads.set(loads.get() + 1);
                        let image: Decoded = Ok(Rc::new(SourceImage(Image::new(1, 1, vec![0; 4]).expect("4 bytes"))));

                        async move { image }.boxed_local()
                    };
                    let mut image = pin!(grid.sources.images.kept((source.url.clone(), (256, 256)), load));

                    asked += 1;
                    distinct.insert(source.url.clone());
                    assert!(matches!(
                        image.as_mut().poll(&mut Context::from_waker(Waker::noop())),
                        Poll::Ready(Ok(_))
                    ));
                }
            }
        }

        (asked, distinct.len(), loads.get())
    }

    #[test]
    fn a_view_decodes_each_source_once() {
        for z in [9, 12, 15] {
            let (asked, distinct, decoded) = decodes(z);

            println!("lambert93 z{z}: {asked} source tiles asked, {distinct} distinct, {decoded} decoded");
            assert_eq!(decoded, distinct, "z{z}: {asked} asked");
            assert!(
                distinct <= super::SOURCE_IMAGES,
                "z{z}: {distinct} sources, more than are kept"
            );
        }
    }
}
