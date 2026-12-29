//! The decoded source images of a raster of another grid (`super::grid::Grid`), kept for the next tiles: neighbouring Web
//! Mercator tiles are drawn from the same source tiles, each downloaded and decoded once while it is kept, a download
//! shared by the tiles that wait for it. `OpenLayers`' reprojection keeps its source tiles in its tile cache the same way.

use super::host::{FetchFailure, RasterHost, SourceImage, TileRequest, with_timeouts};
use super::kept::Kept;
use std::rc::Rc;

/// Source images a raster of another grid keeps decoded (Lambert-93's are 256 × 256: 256 KB each, 24 MB in
/// all): the 54 Web Mercator tiles of a 1920 × 1080 view of
/// `lambert93` (levels 9, 12, 15) are drawn from 70 source tiles, decoded 216 times without them
/// (`a_view_decodes_each_source_once`); the rest leaves room for the tiles a pan or a zoom adds
pub const SOURCE_IMAGES: usize = 96;

/// A source image as its tiles wait for it: decoded, or nothing there (`FetchFailure::Missing`, kept too)
pub type Decoded<I> = Result<Rc<SourceImage<I>>, FetchFailure>;

/// What a raster of another grid keeps of its source tiles (their images, a COG's values), by URL and the size an image
/// is decoded at (pixels): the `SOURCE_IMAGES` last used; released with the raster (its grid), so with the engine on a
/// GPU loss
pub type SourceTiles<T> = Kept<(String, (u32, u32)), T, FetchFailure>;

/// The source images of a raster of another grid
pub struct SourceImages<H: RasterHost> {
    images: SourceTiles<Rc<SourceImage<H::Image>>>,
    /// The colors of a COG of one sample (`RasterOptions.ramp`, else grey over its values)
    pub colors: Option<Rc<super::cog::Colors>>,
}

impl<H: RasterHost> Default for SourceImages<H> {
    fn default() -> Self {
        Self {
            images: Kept::new(SOURCE_IMAGES),
            colors: None,
        }
    }
}

impl<H: RasterHost> SourceImages<H> {
    /// The source image at `url` decoded at `size`: the one kept, else downloaded with `request`'s `reload` and
    /// `urgent` (not its abort: the download is the tiles' that wait for it, under timeouts of its own). A
    /// failure that may pass is not kept: the retry of a tile downloads it again
    ///
    /// # Errors
    ///
    /// No image there (`FetchFailure::Missing`), or its download's or its decoding's failure
    pub async fn image(
        &self,
        url: &str,
        size: (u32, u32),
        blank: &Rc<[(u32, u64)]>,
        request: &TileRequest<'_, H::Abort>,
    ) -> Decoded<H::Image> {
        let (url, blank, reload, urgent) = (url.to_owned(), Rc::clone(blank), request.reload, request.urgent);
        let colors = self.colors.clone();

        self.images
            .get(
                (url.clone(), size),
                download::<H>(url, size, blank, colors, reload, urgent),
            )
            .await
    }
}

/// A source image downloaded and decoded at `size` (a COG's tile: its pixels within the file's image, colored by
/// `colors`), given up past a tile's timeouts
async fn download<H: RasterHost>(
    url: String,
    size: (u32, u32),
    blank: Rc<[(u32, u64)]>,
    colors: Option<Rc<super::cog::Colors>>,
    reload: bool,
    urgent: bool,
) -> Decoded<H::Image> {
    with_timeouts::<H, _>(&url, reload, urgent, async |request| {
        let image = if super::cog::CogTile::of_url(request.url).is_some() {
            H::cog_image(request, colors.as_deref()).await?
        } else {
            let encoded = H::fetch_encoded_image(request, &blank).await?;

            H::decode_sized(encoded, size, request.abort).await?
        };

        Ok(Rc::new(SourceImage(image)))
    })
    .await
}

#[cfg(all(test, feature = "native"))]
mod tests {
    use super::Decoded;
    use crate::xyz::geoplateforme;
    use crate::xyz::grid::Grid;
    use crate::xyz::host::SourceImage;
    use crate::xyz::native::{Image, Native};
    use isard_map::camera::tiles::TileId;
    use std::cell::Cell;
    use std::pin::pin;
    use std::rc::Rc;
    use std::task::{Context, Poll, Waker};

    /// The `lambert93` example's grid (the Géoplateforme's plan IGN in Lambert-93)
    fn lambert93() -> (Grid<Native>, String) {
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
                    let load = async {
                        loads.set(loads.get() + 1);
                        let image: Decoded<Image> =
                            Ok(Rc::new(SourceImage(Image::new(1, 1, vec![0; 4]).expect("4 bytes"))));

                        image
                    };
                    let mut image = pin!(grid.sources.images.get((source.url.clone(), (256, 256)), load));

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
