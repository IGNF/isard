//! A NITF file's images on the map (`map.addNitf`): each image a raster layer in a grid of its own, placed by its four
//! corners and reprojected as a WMTS in another CRS is. The grid is the image's unit square (x across its columns, y
//! minus down its rows), the corners mapping it to longitudes and latitudes bilinearly (`Corners`); its finest level the
//! image's pixels, each coarser level half as fine, down to the level where the image fits one tile. A tile URL
//! `nitf://<file>/<image>/{z}/{x}/{y}` names a tile of 256 × 256 pixels, made from the blocks it covers (decoded once,
//! kept) and averaged where it is coarser; the file is read whole, once. The format itself is read by
//! `graphic_engine::formats::nitf`.

use super::download::ANSWER_TIMEOUT;
use super::kept::Kept;
use super::reprojection::SourceCrs;
use super::tile_matrix_set::{TileMatrix, TileMatrixSet};
use isard_geodesy::crs::longitude_near;
use isard_graphic_engine::formats::bmp;
use isard_graphic_engine::formats::nitf::{Error, File, Image};
use isard_system::{Fetch, FetchError, IntoBytes, Priority, Request, Timeout};
use serde::Serialize;
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

/// Pixels a tile side
pub const TILE: usize = 256;

/// Files kept open on a thread, each whole in memory: the memory they take against downloading a file again (not
/// measured)
const FILES: usize = 8;

/// How long a file may take to download whole: ten minutes, some 100 MB at 1.5 Mbit/s; the tiles that wait for it are
/// asked again meanwhile, without starting it again
const FILE_TIMEOUT: Timeout = Timeout {
    answer: ANSWER_TIMEOUT,
    body: Duration::from_secs(600),
};

/// Bytes of decoded blocks a file keeps for its next tiles (neighbouring tiles and coarser levels share blocks): four
/// CADRG frames' worth, a frame's 36 subframes of 256 × 256 pixels being 9 MB
const KEPT_BLOCK_BYTES: usize = 36 << 20;

/// Blocks a file keeps at most, so that looking for one stays short in an image of blocks of a few pixels
const KEPT_BLOCKS: usize = 1024;

/// The deepest level a tile is asked at: a tile there averages 2¹² × 2¹² pixels into each of its own, an image a million
/// pixels across in one tile. Deeper, the sums of a tile's pixels would pass their `u32`: 255 × 4¹² is the last to fit
const MAX_LEVEL: u8 = 12;

/// The unit square placed on the map by its four corners (longitudes and latitudes: top left, top right, bottom
/// right, bottom left), bilinearly between them: the CRS of a grid known by its corners alone (x from 0 to 1 across, y
/// from 0 to -1 down). Across the antimeridian their longitudes go on past 180° (`Corners::new`)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Corners(pub [[f64; 2]; 4]);

impl Corners {
    /// Corners at these longitudes and latitudes, each within half a turn of the first: an image across the
    /// antimeridian goes on past 180° rather than back round the world. The right corners of an image wider than half
    /// a turn (the whole world's) stay where they are given: brought near the left ones, they would mirror it. One that
    /// wide and across the antimeridian is read as narrower and mirrored: four corners do not tell the two apart
    #[must_use]
    pub fn new(corners: [[f64; 2]; 4]) -> Self {
        let [tl, tr, br, bl] = corners;
        let near = |corner: [f64; 2], to: [f64; 2]| [longitude_near(corner[0], to[0]), corner[1]];
        let (right, below) = (near(tr, tl), near(bl, tl));
        // The turn from the top side to the left side: clockwise in an image that is not mirrored, turned or not
        let turn = (right[0] - tl[0]) * (below[1] - tl[1]) - (right[1] - tl[1]) * (below[0] - tl[0]);
        let width = tr[0] - tl[0];

        if width >= 360.0 || (width >= 180.0 && turn >= 0.0) {
            Self([tl, tr, near(br, tr), below])
        } else {
            Self([tl, right, near(br, tl), below])
        }
    }

    /// An image's outer corners; none where its file does not give them. Corners given at the centers of the corner
    /// pixels (`IGEOLO`) are carried half a pixel outwards
    #[must_use]
    pub fn of_image(image: &Image) -> Option<Self> {
        let given = Self::new(image.corners?);

        if !image.corners_at_pixel_centers || image.columns < 2 || image.rows < 2 {
            return Some(given);
        }

        // The corner pixels' centers are half a pixel inside: 0 and 1 between them are these fractions further out
        let (du, dv) = (0.5 / (image.columns - 1) as f64, 0.5 / (image.rows - 1) as f64);

        Some(Self([
            given.place(-du, -dv),
            given.place(1.0 + du, -dv),
            given.place(1.0 + du, 1.0 + dv),
            given.place(-du, 1.0 + dv),
        ]))
    }

    /// The longitude and latitude of the point `u` across and `v` down the square
    #[must_use]
    pub fn place(&self, u: f64, v: f64) -> [f64; 2] {
        let [tl, tr, br, bl] = self.0;
        let at = |i: usize| (1.0 - v) * ((1.0 - u) * tl[i] + u * tr[i]) + v * ((1.0 - u) * bl[i] + u * br[i]);

        [at(0), at(1)]
    }

    /// How far across and down the square a longitude and latitude are: `place` inverted by Newton's method
    #[must_use]
    pub fn find(&self, [lon, lat]: [f64; 2]) -> [f64; 2] {
        let [tl, tr, br, bl] = self.0;
        let middle = f64::midpoint(tl[0], br[0]);
        // Half a turn from the middle are both sides of the whole world's image: a longitude there stays on its own
        let lon = if (lon - middle).abs() > 180.0 + 1e-9 {
            longitude_near(lon, middle)
        } else {
            lon
        };
        let (mut u, mut v) = (0.5, 0.5);

        for _ in 0..8 {
            let [x, y] = self.place(u, v);
            // The derivatives along u and along v
            let du = [
                (1.0 - v) * (tr[0] - tl[0]) + v * (br[0] - bl[0]),
                (1.0 - v) * (tr[1] - tl[1]) + v * (br[1] - bl[1]),
            ];
            let dv = [
                (1.0 - u) * (bl[0] - tl[0]) + u * (br[0] - tr[0]),
                (1.0 - u) * (bl[1] - tl[1]) + u * (br[1] - tr[1]),
            ];
            let determinant = du[0] * dv[1] - du[1] * dv[0];

            if determinant.abs() < 1e-18 {
                break;
            }

            let (ex, ey) = (lon - x, lat - y);

            u += (ex * dv[1] - ey * dv[0]) / determinant;
            v += (du[0] * ey - du[1] * ex) / determinant;
            if ex.abs() + ey.abs() < 1e-12 {
                break;
            }
        }

        [u, v]
    }
}

impl From<[f64; 8]> for Corners {
    /// The corners from their longitudes and latitudes one after the other
    fn from(c: [f64; 8]) -> Self {
        Self::new([[c[0], c[1]], [c[2], c[3]], [c[4], c[5]], [c[6], c[7]]])
    }
}

impl SourceCrs for Corners {
    fn forward_points(&mut self, points: &mut [f64]) {
        for p in points.as_chunks_mut::<2>().0 {
            let [u, v] = self.find(*p);

            *p = [u, -v];
        }
    }

    fn inverse_points(&mut self, points: &mut [f64]) {
        for p in points.as_chunks_mut::<2>().0 {
            *p = self.place(p[0], -p[1]);
        }
    }
}

/// An image of a file as a raster layer of the map: what `addRaster` takes
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageLayer {
    /// Its tiles' URL template (`nitf://<file>/<image>/{z}/{x}/{y}`)
    pub url: String,
    /// Its grid: the levels of its tiles over its unit square
    pub grid: TileMatrixSet,
    /// Its outer corners, longitude then latitude: top left, top right, bottom right, bottom left
    pub corners: [f64; 8],
}

/// Image `index` of the file at `url` as a raster layer; none without corners or without pixels
#[must_use]
pub fn image_layer(url: &str, index: usize, image: &Image) -> Option<ImageLayer> {
    if image.columns == 0 || image.rows == 0 {
        return None;
    }

    let corners = Corners::of_image(image)?;
    let (columns, rows) = (image.columns as f64, image.rows as f64);
    let levels = (columns.max(rows) / TILE as f64).log2().ceil().max(0.0) as u32;
    let matrices = (0..=levels)
        .map(|level| {
            let pixel = f64::from(1_u32 << level);
            let tile = TILE as f64 * pixel;

            TileMatrix {
                id: level.to_string(),
                resolution: pixel / columns,
                resolution_y: Some(pixel / rows),
                origin: [0.0, 0.0],
                tile_width: TILE as f64,
                tile_height: TILE as f64,
                matrix_width: Some((columns / tile).ceil()),
                matrix_height: Some((rows / tile).ceil()),
                limits: None,
            }
        })
        .collect();
    let [tl, tr, br, bl] = corners.0;
    let least = |i: usize| tl[i].min(tr[i]).min(br[i]).min(bl[i]);
    let greatest = |i: usize| tl[i].max(tr[i]).max(br[i]).max(bl[i]);

    Some(ImageLayer {
        url: format!("nitf://{url}/{index}/{{z}}/{{x}}/{{y}}"),
        grid: TileMatrixSet {
            crs: "corners".to_owned(),
            matrices,
            bounds: Some([least(0), least(1), greatest(0), greatest(1)]),
            name: None,
        },
        corners: [tl[0], tl[1], tr[0], tr[1], br[0], br[1], bl[0], bl[1]],
    })
}

/// A tile of an image of a file, named by its URL
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NitfTile<'a> {
    /// The file's URL
    pub file: &'a str,
    /// The image's index in the file
    pub image: usize,
    /// Its level (0 the image's pixels), column and row
    pub zxy: (u8, usize, usize),
}

impl<'a> NitfTile<'a> {
    /// The tile a URL `nitf://<file>/<image>/{z}/{x}/{y}` names; None for another URL
    #[must_use]
    pub fn of_url(url: &'a str) -> Option<Self> {
        let mut parts = url.strip_prefix("nitf://")?.rsplitn(5, '/');
        let y = parts.next()?.parse().ok()?;
        let x = parts.next()?.parse().ok()?;
        let z = parts.next()?.parse().ok()?;
        let image = parts.next()?.parse().ok()?;
        let file = parts.next().filter(|file| !file.is_empty())?;

        Some(Self {
            file,
            image,
            zxy: (z, x, y),
        })
    }
}

/// A decoded block: its RGBA pixels, none where the file has no such block
type Block = Option<Rc<[u8]>>;

/// A file read whole: its bytes, its images, and its last decoded blocks by image and block, the most recently used
/// last
struct Opened {
    bytes: Vec<u8>,
    file: File,
    blocks: RefCell<Vec<((usize, usize), Block)>>,
}

thread_local! {
    /// The files open on this thread, by URL
    static OPEN: Rc<Kept<String, Rc<Opened>, FetchError>> = Rc::new(Kept::new(FILES));
}

/// The file at `url`, read whole through `fetch` the first time (the tiles of a first view waiting on the one read)
async fn opened<F: Fetch<Body: IntoBytes>>(fetch: &F, url: &str, priority: Priority) -> Result<Rc<Opened>, FetchError> {
    let open = OPEN.with(Rc::clone);

    open.get(url.to_owned(), async {
        let request = Request {
            priority,
            timeout: Some(FILE_TIMEOUT),
            ..Request::new(url)
        };
        let bytes = fetch
            .fetch(&request)
            .await?
            // Not kept, as a file that cannot be read is: it may be put there later
            .ok_or(FetchError::Status(404))?
            .into_bytes();
        let file = File::parse(&bytes).map_err(|error| FetchError::Unreadable(error.to_string()))?;

        Ok(Rc::new(Opened {
            bytes,
            file,
            blocks: RefCell::default(),
        }))
    })
    .await
}

/// The images of a file to draw
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ImageLayers {
    /// Each as a raster layer
    pub layers: Vec<ImageLayer>,
    /// The images left out for their compression, as a sentence for the page or the application to say once
    pub unread: Option<String>,
}

/// The images of the file at `url` (absolute) as raster layers: those of the numbers `asked`, in their order, else all
/// of the file; an image without corners is left out
///
/// # Errors
///
/// As a sentence: the file could not be read, is not a NITF file, or its images are of a compression isard does not
/// read (all of them, or one asked for)
pub async fn layers<F: Fetch<Body: IntoBytes>>(
    fetch: &F,
    url: &str,
    asked: Option<&[usize]>,
) -> Result<ImageLayers, String> {
    let open = opened(fetch, url, Priority::High)
        .await
        .map_err(|error| error.to_string())?;

    layers_of(url, &open.file.images, asked)
}

/// `layers`, of a file's `images`
fn layers_of(url: &str, images: &[Result<Image, Error>], asked: Option<&[usize]>) -> Result<ImageLayers, String> {
    if let Some(asked) = asked {
        let layers = asked
            .iter()
            .filter_map(|&index| match images.get(index)? {
                Ok(image) => image_layer(url, index, image).map(Ok),
                Err(error) => Some(Err(format!("image {index}: {error}"))),
            })
            .collect::<Result<_, _>>()?;

        return Ok(ImageLayers { layers, unread: None });
    }

    let unread: Vec<String> = images
        .iter()
        .enumerate()
        .filter_map(|(index, image)| Some(format!("image {index}: {}", image.as_ref().err()?)))
        .collect();
    let unread = (!unread.is_empty()).then(|| unread.join("; "));

    match unread {
        Some(unread) if images.iter().all(Result::is_err) => Err(unread),
        unread => Ok(ImageLayers {
            layers: images
                .iter()
                .enumerate()
                .filter_map(|(index, image)| image_layer(url, index, image.as_ref().ok()?))
                .collect(),
            unread,
        }),
    }
}

/// A tile of an image as a BMP picture of `TILE` × `TILE` pixels (RGBA as they are: every platform's decoder reads
/// it, nothing to decompress), transparent where the image has nothing; None past the image; `priority` its file's
/// request's. `fetch` is not given up with the tile: the file is that of all its tiles, and goes on downloading for
/// them
///
/// # Errors
///
/// The file could not be read, or is not a NITF file (`FetchError::Unreadable`)
pub async fn tile<F: Fetch<Body: IntoBytes>>(
    fetch: &F,
    tile: &NitfTile<'_>,
    priority: Priority,
) -> Result<Option<Vec<u8>>, FetchError> {
    let open = opened(fetch, tile.file, priority).await?;
    let pixels = open.tile_pixels(tile.image, tile.zxy);

    Ok(pixels.map(|pixels| bmp::rgba(&pixels, TILE, TILE)))
}

impl Opened {
    /// Block `block` of image `index` decoded, kept for the next tiles within `KEPT_BLOCK_BYTES` and `KEPT_BLOCKS`
    fn block(&self, index: usize, image: &Image, block: usize) -> Block {
        let mut blocks = self.blocks.borrow_mut();

        if let Some(at) = blocks.iter().position(|(key, _)| *key == (index, block)) {
            let entry = blocks.remove(at);
            let pixels = entry.1.clone();

            blocks.push(entry);

            return pixels;
        }

        let pixels: Block = image.block_pixels(&self.bytes, block).map(Into::into);
        let bytes_of = |block: &Block| block.as_ref().map_or(0, |pixels| pixels.len());
        let mut kept: usize = blocks.iter().map(|(_, block)| bytes_of(block)).sum::<usize>() + bytes_of(&pixels);

        while (kept > KEPT_BLOCK_BYTES || blocks.len() >= KEPT_BLOCKS) && !blocks.is_empty() {
            kept -= bytes_of(&blocks.remove(0).1);
        }
        blocks.push(((index, block), pixels.clone()));

        pixels
    }

    /// The RGBA pixels of tile `x`, `y` of level `z` of image `index`: each the mean of the 2ᶻ × 2ᶻ pixels of the image
    /// it covers, as opaque as the image has of them (none past its edges, nor in its missing blocks, nor where a block
    /// is transparent); None past the image
    fn tile_pixels(&self, index: usize, (z, x, y): (u8, usize, usize)) -> Option<Vec<u8>> {
        let image = self.file.images.get(index)?.as_ref().ok()?;

        if z > MAX_LEVEL {
            return None;
        }

        // The image's pixels the tile covers, from its top left
        let span = TILE << z;
        let (x0, y0) = (x.checked_mul(span)?, y.checked_mul(span)?);

        if x0 >= image.columns || y0 >= image.rows || image.block_width == 0 || image.block_height == 0 {
            return None;
        }

        let (x1, y1) = ((x0 + span).min(image.columns), (y0 + span).min(image.rows));
        let (block_width, block_height) = (image.block_width, image.block_height);
        let last_column = ((x1 - 1) / block_width).min(image.blocks_per_row.saturating_sub(1));
        let last_row = ((y1 - 1) / block_height).min(image.blocks_per_column.saturating_sub(1));
        // The colors summed and the pixels counted for each pixel of the tile
        let mut sums = vec![[0_u32; 4]; TILE * TILE];

        for row in y0 / block_height..=last_row {
            for column in x0 / block_width..=last_column {
                let Some(block) = self.block(index, image, row * image.blocks_per_row + column) else {
                    continue;
                };
                let (left, top) = (column * block_width, row * block_height);

                for py in top.max(y0)..(top + block_height).min(y1) {
                    let line = &mut sums[((py - y0) >> z) * TILE..][..TILE];
                    let from = &block[((py - top) * block_width + left.max(x0) - left) * 4..];
                    let across = left.max(x0)..(left + block_width).min(x1);

                    // A block's pixels are opaque or transparent, black then: those are not of the mean
                    for (px, pixel) in across.zip(from.as_chunks::<4>().0).filter(|(_, pixel)| pixel[3] != 0) {
                        let sum = &mut line[(px - x0) >> z];

                        sum[0] += u32::from(pixel[0]);
                        sum[1] += u32::from(pixel[1]);
                        sum[2] += u32::from(pixel[2]);
                        sum[3] += 1;
                    }
                }
            }
        }

        let covered = 1_u32 << (2 * u32::from(z));
        let mut pixels = Vec::with_capacity(TILE * TILE * 4);

        for [r, g, b, count] in sums {
            let mean = |sum: u32| sum.checked_div(count).unwrap_or(0) as u8;

            pixels.extend_from_slice(&[mean(r), mean(g), mean(b), (count * 255 / covered) as u8]);
        }

        Some(pixels)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An image of `columns` × `rows` grey pixels in blocks of `block` pixels a side, each pixel its column's number,
    /// its corners over 2° of longitude and 1° of latitude from 6° east, 45° north
    fn opened(columns: usize, rows: usize, block: usize) -> Opened {
        let (across, down) = (columns.div_ceil(block), rows.div_ceil(block));
        let pixels = (0..across * down)
            .flat_map(|b| (0..block * block).map(move |p| ((b % across) * block + p % block) as u8))
            .collect::<Vec<u8>>();
        let image = Image {
            rows,
            columns,
            blocks_per_row: across,
            blocks_per_column: down,
            block_width: block,
            block_height: block,
            bands: 1,
            bits_per_pixel: 8,
            representation: "MONO".to_owned(),
            compression: "NC".to_owned(),
            mode: "B".to_owned(),
            corners: Some([[6.0, 45.0], [8.0, 45.0], [8.0, 44.0], [6.0, 44.0]]),
            corners_at_pixel_centers: false,
            luts: Vec::new(),
            block_offsets: (0..across * down).map(|b| Some(b * block * block)).collect(),
            data_end: pixels.len(),
            rpf_tables: None,
        };

        Opened {
            bytes: pixels,
            file: File {
                version: "02.10".to_owned(),
                images: vec![Ok(image)],
            },
            blocks: RefCell::default(),
        }
    }

    #[test]
    fn a_tile_url_names_its_file_image_and_tile() {
        let tile = NitfTile::of_url("nitf://https://example.org/a/b.ntf/2/3/4/5");

        assert_eq!(
            tile,
            Some(NitfTile {
                file: "https://example.org/a/b.ntf",
                image: 2,
                zxy: (3, 4, 5)
            })
        );
        assert_eq!(NitfTile::of_url("https://example.org/a/b.ntf/2/3/4/5"), None);
        assert_eq!(NitfTile::of_url("nitf:///0/0/0/0"), None);
    }

    #[test]
    fn corners_place_the_unit_square_and_find_a_place_back() {
        let mut corners = Corners([[6.0, 45.0], [8.0, 45.2], [8.1, 44.0], [6.1, 44.1]]);

        assert_eq!(corners.place(0.0, 0.0), [6.0, 45.0]);
        assert_eq!(corners.place(1.0, 1.0), [8.1, 44.0]);

        let mut points = [0.25, -0.75, 1.0, 0.0];

        corners.inverse_points(&mut points);
        corners.forward_points(&mut points);
        for (found, expected) in points.iter().zip([0.25, -0.75, 1.0, 0.0]) {
            assert!((found - expected).abs() < 1e-9, "{found} for {expected}");
        }
    }

    #[test]
    fn corners_at_pixel_centers_are_carried_half_a_pixel_out() {
        let mut image = opened(5, 3, 8).file.images.remove(0).expect("an image read");

        image.corners_at_pixel_centers = true;

        // 2° over the 4 pixels between the centers: half a pixel is 0.25°; 1° over 2 pixels down: 0.25° too
        let outer = Corners::of_image(&image).map(|corners| corners.0);

        assert_eq!(
            outer,
            Some([[5.75, 45.25], [8.25, 45.25], [8.25, 43.75], [5.75, 43.75]])
        );
    }

    #[test]
    fn an_image_has_levels_down_to_one_tile_over_its_unit_square() {
        let image = opened(1000, 300, 64).file.images.remove(0).expect("an image read");
        let layer = image_layer("https://example.org/a.ntf", 0, &image).expect("an image with corners");
        let matrices = &layer.grid.matrices;

        assert_eq!(layer.url, "nitf://https://example.org/a.ntf/0/{z}/{x}/{y}");
        assert_eq!(layer.grid.bounds, Some([6.0, 44.0, 8.0, 45.0]));
        assert_eq!(matrices.len(), 3);
        assert_eq!(
            (matrices[0].matrix_width, matrices[0].matrix_height),
            (Some(4.0), Some(2.0))
        );
        assert_eq!(
            (matrices[2].matrix_width, matrices[2].matrix_height),
            (Some(1.0), Some(1.0))
        );
        assert_eq!(
            (matrices[1].resolution, matrices[1].resolution_y),
            (2.0 / 1000.0, Some(2.0 / 300.0))
        );
    }

    #[test]
    fn an_image_of_a_compression_not_read_is_left_out_of_the_others_and_said() {
        let read = || opened(100, 100, 64).file.images.remove(0);
        let unread = || Err(Error::Compression("C8".to_owned()));
        let urls = |images: &[Result<Image, Error>], asked: Option<&[usize]>| {
            layers_of("a.ntf", images, asked).map(|l| {
                let urls: Vec<String> = l.layers.into_iter().map(|layer| layer.url).collect();

                (urls, l.unread)
            })
        };
        let second = || vec!["nitf://a.ntf/1/{z}/{x}/{y}".to_owned()];
        let said = "image 0: a NITF image of compression C8 is not read (NC, C3, C4)".to_owned();

        assert_eq!(urls(&[unread(), read()], None), Ok((second(), Some(said.clone()))));
        // Asked for by its number: an error, unless another is
        assert_eq!(urls(&[unread(), read()], Some(&[1])), Ok((second(), None)));
        assert_eq!(urls(&[unread(), read()], Some(&[1, 0])), Err(said.clone()));
        assert_eq!(urls(&[unread()], None), Err(said));

        // An image without corners: read, not placed, not said
        let mut nowhere = read().expect("an image");

        nowhere.corners = None;
        assert_eq!(urls(&[Ok(nowhere), read()], None), Ok((second(), None)));
    }

    #[test]
    fn a_tile_of_the_finest_level_is_the_image_s_pixels_transparent_past_its_edge() {
        let open = opened(300, 40, 64);
        let tile = open.tile_pixels(0, (0, 1, 0)).expect("a tile within the image");
        let pixel = |x: usize, y: usize| &tile[(y * TILE + x) * 4..][..4];

        // The tile starts at column 256: its pixel 3 is column 259, the image ends at column 300 and at row 40
        assert_eq!(pixel(3, 0), [3, 3, 3, 255]);
        assert_eq!(pixel(43, 39), [43, 43, 43, 255]);
        assert_eq!(pixel(44, 0), [0, 0, 0, 0]);
        assert_eq!(pixel(3, 40), [0, 0, 0, 0]);
        assert_eq!(open.tile_pixels(0, (0, 2, 0)), None);
        assert_eq!(open.tile_pixels(0, (0, 0, 1)), None);
    }

    #[test]
    fn a_coarser_tile_averages_the_pixels_it_covers_across_blocks() {
        let open = opened(300, 40, 64);
        let tile = open.tile_pixels(0, (1, 0, 0)).expect("a tile within the image");
        let pixel = |x: usize, y: usize| &tile[(y * TILE + x) * 4..][..4];

        // Columns 62 and 63 of one block; columns 64 and 65 of the next; the mean rounded down
        assert_eq!(pixel(31, 0), [62, 62, 62, 255]);
        assert_eq!(pixel(32, 5), [64, 64, 64, 255]);
        // Rows 38 and 39 are the image's last: pixel row 19 whole, row 20 empty
        assert_eq!(pixel(0, 19)[3], 255);
        assert_eq!(pixel(0, 20)[3], 0);
        assert_eq!(open.tile_pixels(0, (1, 1, 0)), None);
    }

    #[test]
    fn an_image_across_the_antimeridian_goes_the_short_way() {
        let corners = Corners::from([179.9, 1.0, -179.9, 1.0, -179.9, 0.0, 179.9, 0.0]);
        let close = |found: [f64; 2], expected: [f64; 2]| {
            assert!(
                (found[0] - expected[0]).abs() < 1e-9 && (found[1] - expected[1]).abs() < 1e-9,
                "{found:?} for {expected:?}"
            );
        };

        close(corners.place(0.5, 0.5), [180.0, 0.5]);
        // 179.95° west, three quarters of the way across, however it is written
        close(corners.find([-179.95, 0.5]), [0.75, 0.5]);
        close(corners.find([180.05, 0.5]), [0.75, 0.5]);

        let mut image = opened(100, 100, 64).file.images.remove(0).expect("an image read");

        image.corners = Some([[179.9, 1.0], [-179.9, 1.0], [-179.9, 0.0], [179.9, 0.0]]);
        let [west, _, east, _] = image_layer("a.ntf", 0, &image)
            .and_then(|l| l.grid.bounds)
            .expect("bounds");

        assert!((east - west - 0.2).abs() < 1e-9, "{west} {east}");
    }

    #[test]
    fn an_image_wider_than_half_the_world_keeps_its_width() {
        let upright = |west: f64, east: f64| Corners::from([west, 80.0, east, 80.0, east, -80.0, west, -80.0]);
        let world = upright(-180.0, 180.0);

        assert_eq!(world.place(0.75, 0.5), [90.0, 0.0]);
        assert_eq!(
            [-180.0, 90.0, 180.0].map(|lon| world.find([lon, 0.0])[0]),
            [0.0, 0.75, 1.0]
        );
        assert_eq!(upright(-120.0, 100.0).place(0.5, 0.5), [-10.0, 0.0]);

        // The world's corners given at the centers of its corner pixels: a pixel wider, and still when read again
        let mut image = opened(4, 3, 8).file.images.remove(0).expect("an image read");

        image.corners = Some(world.0);
        image.corners_at_pixel_centers = true;

        let outer = image_layer("a.ntf", 0, &image).expect("an image with corners").corners;

        assert_eq!([outer[0], outer[2]], [-240.0, 240.0]);
        assert_eq!(Corners::from(outer).place(0.5, 0.5), [0.0, 0.0]);
    }

    #[test]
    fn an_image_upside_down_is_not_taken_round_the_world() {
        // Its top left corner to the south-east, as an image taken flying south
        let turned = Corners::from([8.0, 44.0, 6.0, 44.0, 6.0, 45.0, 8.0, 45.0]);
        let across = Corners::from([-179.9, 0.0, 179.9, 0.0, 179.9, 1.0, -179.9, 1.0]);

        assert_eq!(turned.place(0.5, 0.5), [7.0, 44.5]);
        assert!((across.place(0.5, 0.5)[0] + 180.0).abs() < 1e-9);
    }

    #[test]
    fn the_transparent_pixels_of_a_block_are_not_of_a_tile_s_colors() {
        let open = opened(64, 64, 64);
        // Every other column transparent, as a JPEG block's pixels past its picture
        let block: Vec<u8> = (0..64 * 64)
            .flat_map(|p| if p % 2 == 0 { [200, 100, 50, 255] } else { [0; 4] })
            .collect();

        open.blocks.borrow_mut().push(((0, 0), Some(block.into())));

        let coarse = open.tile_pixels(0, (1, 0, 0)).expect("a tile within the image");
        let fine = open.tile_pixels(0, (0, 0, 0)).expect("a tile within the image");

        assert_eq!(coarse[..4], [200, 100, 50, 127]);
        assert_eq!(fine[..8], [200, 100, 50, 255, 0, 0, 0, 0]);
    }
}
