//! Cloud-Optimized `GeoTIFF`: a tiled TIFF (`graphic_engine::formats::tiff`) as a source of tiles in its own grid.
//! Its head read once by range requests: its levels (the full image and its overviews) are the matrices of a grid in
//! its CRS (`reprojection`), each tile a range of the file; where its pixels stand and its CRS's EPSG code come from
//! its `GeoTIFF` keys. A tile is named `cog://<file>/<level>/<column>/<row>` (level 0 the full image), as a tile of an
//! archive is (`archive`).
//!
//! A tile becomes an image for a raster (`image`: RGB, or one sample colored by a ramp, else grey; a JPEG or WebP
//! tile as its bytes for the platform's decoder) or values for the relief (`values`: its first sample), its pixels
//! past the image's edge left out. The values of a Web Mercator tile are sampled from the mosaic of its plan
//! (`resample_values`), as the GPU samples the colors.

use super::archive::{self, Ranges};
use super::reprojection::{Matrix, Plan, SourceCrs};
use crate::tile_template::{FileKind, tile_of_file};
use isard_data::bounds;
use isard_graphic_engine::formats::bytes::ReadBytes;
use isard_graphic_engine::formats::tiff::{self, Decoding, SampleFormat, Samples, Tiles, photometric, tag};
use isard_graphic_engine::renderer::pages::slots::CELLS;
use isard_system::{Fetch, FetchError, IntoBytes, Priority};
use std::rc::Rc;

/// The `GeoTIFF` keys read
mod key {
    /// 2: a pixel's coordinates are its center's
    pub const RASTER_TYPE: u16 = 1025;
    pub const GEOGRAPHIC_CRS: u16 = 2048;
    pub const PROJECTED_CRS: u16 = 3072;
    /// The code of a CRS of the file's own
    pub const USER_DEFINED: u32 = 32767;
}

/// The value of no data written in GDAL's tag, as the samples hold it: 32-bit floats (`single`) hold the float nearest
/// the decimal text (`-9999.9`, `-3.40282347e+38`)
#[must_use]
pub fn no_data(text: &str, single: bool) -> Option<f64> {
    let value: f64 = text.trim().parse().ok()?;

    Some(if single { f64::from(value as f32) } else { value })
}

/// A COG's head: its levels, how its tiles decode, and where its pixels stand
#[derive(Clone, Debug, PartialEq)]
pub struct Cog {
    /// The full image, then its overviews, the finest first
    pub levels: Vec<Tiles>,
    /// How its tiles decode, the same for every level
    pub decoding: Decoding,
    /// The EPSG code of its CRS; None for one of its own
    pub epsg: Option<u32>,
    /// The top-left corner of its top-left pixel (CRS units)
    pub origin: [f64; 2],
    /// The width and height of a pixel of the full image (CRS units)
    pub resolution: [f64; 2],
    /// The value of no data
    pub no_data: Option<f64>,
}

/// The colors of one sample's values: 256 texels RGBA from `min` to `max`
#[derive(Clone, Debug, PartialEq)]
pub struct Colors {
    /// 256 colors, red, green, blue and alpha
    pub rgba: Vec<u8>,
    /// The value of the first color
    pub min: f64,
    /// The value of the last color
    pub max: f64,
}

impl Colors {
    /// A ramp's: its 256 texels, from the least to the greatest of its `values`, in any order; from 0 to 1 without any
    #[must_use]
    pub fn over(values: &[f64], rgba: Vec<u8>) -> Self {
        let least = values.iter().copied().reduce(f64::min).unwrap_or(0.0);
        let greatest = values.iter().copied().reduce(f64::max).unwrap_or(1.0);

        Self {
            rgba,
            min: least,
            max: greatest,
        }
    }
}

/// A tile of a COG named by its URL
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CogTile<'a> {
    /// The file's URL
    pub file: &'a str,
    /// Its level (0: the full image), column and row from the north
    pub position: (usize, u32, u32),
}

impl<'a> CogTile<'a> {
    /// The tile a URL `cog://<file>/<level>/<column>/<row>` names; None for another URL
    #[must_use]
    pub fn of_url(url: &'a str) -> Option<Self> {
        let (file, position) = tile_of_file(url, "cog://")?;

        Some(Self { file, position })
    }
}

/// The template of the tiles of the COG at `file`, for its grid's plans (`crate::tile_template::grid_tile_url`)
#[must_use]
pub fn template(file: &str) -> String {
    format!("cog://{file}/{{z}}/{{x}}/{{y}}")
}

/// Whether a URL is a `GeoTIFF`'s (`.tif`, `.tiff`, before its query): read as a COG; not a template of tiles that are
/// `GeoTIFF`s (`{z}`)
#[must_use]
pub fn is_cog(url: &str) -> bool {
    let path = url.split(['?', '#']).next().unwrap_or(url);
    let extension = path.rsplit_once('.').map_or("", |(_, extension)| extension);

    !url.contains("{z}") && (extension.eq_ignore_ascii_case("tif") || extension.eq_ignore_ascii_case("tiff"))
}

impl Cog {
    /// The head of the COG `file`: its levels (masks left out), how its tiles decode, its CRS and its pixels' place
    ///
    /// # Errors
    ///
    /// The file could not be read, is no TIFF, is not tiled, has no pixel, is of separate planes, rotated or without its
    /// place
    pub async fn read(file: &impl ReadBytes) -> Result<Self, String> {
        let tiff = tiff::read(file).await?;
        let full = tiff.directories.first().ok_or("a TIFF without an image")?;

        // Also when its overviews are tiled, as `gdaladdo` writes those of a striped image
        let Some(image) = full.tiles() else {
            return Err("a TIFF that is not tiled: made a COG by `gdal_translate -of COG in.tif out.tif`".to_owned());
        };
        // A level without a pixel has no resolution
        let has_pixels = |level: &Tiles| level.size.0 > 0 && level.size.1 > 0;

        if !has_pixels(&image) {
            return Err("a TIFF whose image has no width or no height".to_owned());
        }

        let mut levels: Vec<Tiles> = tiff
            .directories
            .iter()
            .enumerate()
            .filter(|(i, directory)| *i == 0 || directory.is_overview())
            .filter_map(|(_, directory)| directory.tiles())
            .filter(has_pixels)
            .collect();

        levels.sort_by_key(|level| std::cmp::Reverse(level.size.0));

        // The keys held in the directory itself (location 0), four numbers each after the four of its header
        let keys = full.numbers(tag::GEO_KEYS);
        let geo_key = |wanted: u16| {
            keys.as_chunks::<4>()
                .0
                .iter()
                .skip(1)
                .find(|k| k[0] as u16 == wanted && k[1] as u16 == 0)
                .map(|k| k[3] as u32)
        };
        let code = geo_key(key::PROJECTED_CRS).or_else(|| geo_key(key::GEOGRAPHIC_CRS));
        let (origin, resolution) = placement(full, geo_key(key::RASTER_TYPE) == Some(2))?;
        let decoding = full.decoding(tiff.little)?;
        let single = decoding.format == SampleFormat::Float && decoding.bits == 32;

        Ok(Self {
            levels,
            epsg: code.filter(|&code| code != key::USER_DEFINED),
            origin,
            resolution,
            no_data: full.text(tag::NO_DATA).and_then(|text| no_data(&text, single)),
            decoding,
        })
    }

    /// Its levels as the matrices of a grid in its CRS, named by their index
    #[must_use]
    pub fn matrices(&self) -> Vec<Matrix> {
        let full = self.levels[0].size;

        self.levels
            .iter()
            .enumerate()
            .map(|(id, level)| {
                let (across, down) = level.across();

                Matrix {
                    id: id.to_string(),
                    // An overview's pixels: the full image's, as many times larger as it is smaller
                    resolution: self.resolution[0] * f64::from(full.0) / f64::from(level.size.0),
                    resolution_y: self.resolution[1] * f64::from(full.1) / f64::from(level.size.1),
                    origin: self.origin,
                    tile_width: f64::from(level.tile.0),
                    tile_height: f64::from(level.tile.1),
                    matrix_width: f64::from(across),
                    matrix_height: f64::from(down),
                    limits: None,
                }
            })
            .collect()
    }

    /// The box of its image in its CRS: minimum x, minimum y, maximum x, maximum y
    #[must_use]
    pub fn extent(&self) -> [f64; 4] {
        let (width, height) = self.levels[0].size;
        let [x, y] = self.origin;

        [
            x,
            y - f64::from(height) * self.resolution[1],
            x + f64::from(width) * self.resolution[0],
            y,
        ]
    }

    /// Whether its pixels are one sample to color by a ramp (elevations, a simulation's values), rather than colors,
    /// indices of the file's own, bytes shown grey as they are, or images
    #[must_use]
    pub fn takes_colors(&self) -> bool {
        let d = &self.decoding;
        let colored = d.palette.is_some() || self.is_rgb();

        !(d.is_encoded_image() || colored || (d.bits == 8 && d.format == SampleFormat::Unsigned))
    }

    /// Whether a pixel is its red, its green and its blue
    fn is_rgb(&self) -> bool {
        self.decoding.samples >= 3 && self.decoding.photometric == photometric::RGB
    }

    /// Whether `value` is no data: NaN or the file's value of no data
    fn missing(&self, value: f64) -> bool {
        value.is_nan() || self.no_data == Some(value)
    }

    /// The pixels of a tile within the image as RGBA, `within.0` × `within.1`, from its `samples` (a tile of `tile`
    /// pixels): RGB, of 8 or 16 bits, or the first sample colored by `colors`, else by the file's palette, else grey,
    /// with the alpha the file has, apart from the colors. No data transparent, nor an index past the palette
    #[must_use]
    pub fn rgba(&self, samples: &Samples, tile: (u32, u32), within: (u32, u32), colors: Option<&Colors>) -> Vec<u8> {
        let s = self.decoding.samples;
        let shift = if self.decoding.bits == 16 { 8 } else { 0 };
        let byte = |value: f64| (value as i64 >> shift).clamp(0, 255) as u8;
        let alpha_of = |at: usize| self.decoding.alpha.map_or(255, |alpha| byte(samples.get(at + alpha)));
        let rgb = self.is_rgb();
        let palette = self.decoding.palette.as_deref();
        let white_is_zero = self.decoding.photometric == photometric::WHITE_IS_ZERO;
        // The color of a first sample without a ramp: its palette's (none past it), else a grey
        let plain = |value: f64| match palette {
            Some(palette) => palette.get(value as usize).copied(),
            None if white_is_zero => Some([255 - byte(value); 3]),
            None => Some([byte(value); 3]),
        };
        let scale = colors.map(|c| 255.0 / if c.max > c.min { c.max - c.min } else { 1.0 });
        let mut out = vec![0; within.0 as usize * within.1 as usize * 4];
        // A color the file multiplied by its alpha, given back apart from it
        let straight = |color: u8, alpha: u8| {
            if self.decoding.premultiplied && alpha > 0 {
                (u32::from(color) * 255 / u32::from(alpha)).min(255) as u8
            } else {
                color
            }
        };

        for (row, line) in out.chunks_exact_mut(within.0 as usize * 4).enumerate() {
            let start = row * tile.0 as usize * s;

            for (col, pixel) in line.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let at = start + col * s;
                let first = samples.get(at);

                if rgb {
                    let (green, blue) = (samples.get(at + 1), samples.get(at + 2));

                    if self.missing(first) && self.missing(green) && self.missing(blue) {
                        continue;
                    }

                    let alpha = alpha_of(at);

                    let [red, green, blue] = [first, green, blue].map(|value| straight(byte(value), alpha));

                    pixel.copy_from_slice(&[red, green, blue, alpha]);
                    continue;
                }
                if self.missing(first) {
                    continue;
                }

                let alpha = alpha_of(at);

                match (colors, scale) {
                    (Some(colors), Some(scale)) => {
                        let t = 4 * ((first - colors.min) * scale).round().clamp(0.0, 255.0) as usize;

                        pixel[..3].copy_from_slice(&colors.rgba[t..t + 3]);
                        pixel[3] = (u32::from(colors.rgba[t + 3]) * u32::from(alpha) / 255) as u8;
                    }
                    _ => {
                        if let Some(color) = plain(first) {
                            let [red, green, blue] = color.map(|value| straight(value, alpha));

                            pixel.copy_from_slice(&[red, green, blue, alpha]);
                        }
                    }
                }
            }
        }

        out
    }

    /// The values of a tile within the image, `within.0` × `within.1`: its first sample, NaN where there is no data
    #[must_use]
    pub fn values(&self, samples: &Samples, tile: (u32, u32), within: (u32, u32)) -> Vec<f32> {
        let s = self.decoding.samples;

        (0..within.1 as usize)
            .flat_map(|row| (0..within.0 as usize).map(move |col| (row * tile.0 as usize + col) * s))
            .map(|at| {
                let value = samples.get(at);

                if self.missing(value) { f32::NAN } else { value as f32 }
            })
            .collect()
    }
}

/// Where the pixels stand: the corner of the top-left pixel and a pixel's width and height (CRS units)
fn placement(full: &tiff::Directory, pixel_is_point: bool) -> Result<([f64; 2], [f64; 2]), String> {
    let matrix = full.numbers(tag::TRANSFORMATION);
    let ((ox, oy), (sx, sy)) = if matrix.len() >= 16 {
        if matrix[1] != 0.0 || matrix[4] != 0.0 {
            return Err("a rotated GeoTIFF is not read".to_owned());
        }
        if matrix[0] <= 0.0 || matrix[5] >= 0.0 {
            return Err("a GeoTIFF stored south up or east to west is not read".to_owned());
        }
        ((matrix[3], matrix[7]), (matrix[0], -matrix[5]))
    } else {
        let &[sx, sy, ..] = full.numbers(tag::PIXEL_SCALE) else {
            return Err("a GeoTIFF without its place (no pixel scale)".to_owned());
        };
        // A negative height is read as a positive one: as GDAL, which takes the file for north up
        let sy = sy.abs();
        // Pixel (i, j) stands at (x, y)
        let &[column, row, _, x, y, ..] = full.numbers(tag::TIEPOINT) else {
            return Err("a GeoTIFF without its place (no tie point)".to_owned());
        };

        ((x - column * sx, y + row * sy), (sx, sy))
    };
    let is_placed = sx > 0.0 && sy > 0.0 && [ox, oy, sx, sy].iter().all(|number| number.is_finite());

    if !is_placed {
        return Err(format!(
            "a GeoTIFF whose pixels of {sx} by {sy} at {ox}, {oy} have no place"
        ));
    }

    // A point's coordinates are those of its pixel's center
    let shift = if pixel_is_point { 0.5 } else { 0.0 };

    Ok(([ox - shift * sx, oy + shift * sy], [sx, sy]))
}

/// The longitudes and latitudes around a box of a CRS (17 points of each edge projected): west, south, east, north;
/// None where none of them has any. Its edges bound a box that holds no pole; one round a pole reaches it, at every
/// longitude
#[must_use]
pub fn lon_lat_bounds([x0, y0, x1, y1]: [f64; 4], crs: &mut dyn SourceCrs) -> Option<[f64; 4]> {
    let mut points: Vec<f64> = (0..=16)
        .flat_map(|i| {
            let t = f64::from(i) / 16.0;
            let (x, y) = (x0 + (x1 - x0) * t, y0 + (y1 - y0) * t);

            [x, y0, x, y1, x0, y, x1, y]
        })
        .collect();

    crs.inverse_points(&mut points);

    let found = points
        .as_chunks::<2>()
        .0
        .iter()
        .filter(|p| p[0].is_finite() && p[1].is_finite());
    let bounds = found.fold(
        [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY],
        |[w, s, e, n], p| [w.min(p[0]), s.min(p[1]), e.max(p[0]), n.max(p[1])],
    );

    if bounds[0] > bounds[2] {
        return None;
    }

    let [west, south, east, north] = bounds;
    let mut holds = |latitude: f64| {
        let mut pole = [0.0, latitude];

        crs.forward_points(&mut pole);

        pole[0] > x0 && pole[0] < x1 && pole[1] > y0 && pole[1] < y1
    };

    Some(if holds(90.0) {
        [-180.0, south, 180.0, 90.0]
    } else if holds(-90.0) {
        [-180.0, -90.0, 180.0, north]
    } else {
        [west, south, east, north]
    })
}

/// The head of the COG at `url`, read once and kept with the thread's open files
///
/// # Errors
///
/// The request that failed, else `Cog::read`'s (`FetchError::Unreadable`)
pub async fn open<F: Fetch<Body: IntoBytes>>(fetch: &F, url: &str, priority: Priority) -> Result<Rc<Cog>, FetchError> {
    let file = archive::opened(FileKind::Cog, url);
    let cog = file
        .cog()
        .ok_or_else(|| FetchError::Unreadable("not opened as a COG".to_owned()))?;
    let bytes = Ranges::new(fetch, url, priority, &file);

    cog.get_or_load(async { Cog::read(&bytes).await.map(Rc::new).map_err(|why| bytes.failure(why)) })
        .await
}

/// A tile of a COG as its file holds it: its samples and its pixels within the image, or the image a platform decodes
enum Read {
    Samples(Samples, (u32, u32), (u32, u32)),
    Encoded(Vec<u8>, (u32, u32), (u32, u32)),
}

/// The tile `tile` read from its file; None where the file has none
async fn read<F: Fetch<Body: IntoBytes>>(
    fetch: &F,
    tile: &CogTile<'_>,
    priority: Priority,
) -> Result<Option<(Rc<Cog>, Read)>, FetchError> {
    let cog = open(fetch, tile.file, priority).await?;
    let (level, col, row) = tile.position;
    let Some(tiles) = cog.levels.get(level) else {
        return Ok(None);
    };
    let Some(((offset, length), within)) = tiles.tile(col, row) else {
        return Ok(None);
    };

    // No tile takes more once decoded: a damaged length would ask for the rest of the file
    bounds::decoded_size(&[usize::try_from(length).unwrap_or(usize::MAX)])
        .map_err(|error| FetchError::Unreadable(format!("a TIFF tile of {length} bytes: {error}")))?;

    let file = archive::opened(FileKind::Cog, tile.file);
    let file = Ranges::new(fetch, tile.file, priority, &file);
    let bytes = file.read_bytes(offset, length).await.map_err(|why| file.failure(why))?;
    let read = if let Some(image) = cog.decoding.encoded_image(&bytes) {
        Read::Encoded(image, tiles.tile, within)
    } else {
        let (width, height) = tiles.tile;
        let samples = cog
            .decoding
            .samples(&bytes, width as usize, height as usize)
            .map_err(FetchError::Unreadable)?;

        Read::Samples(samples, tiles.tile, within)
    };

    Ok(Some((cog, read)))
}

/// A tile of a COG for a raster
#[derive(Clone, Debug, PartialEq)]
pub enum Image {
    /// Its pixels within the image, RGBA with a straight alpha, and their width and height
    Pixels(Vec<u8>, (u32, u32)),
    /// A JPEG or WebP image for the platform's decoder: a whole tile (`tile`: its width and height), of which the
    /// pixels within the file's image are the top-left `within`
    Encoded {
        /// The image's bytes
        bytes: Vec<u8>,
        /// A tile's width and height
        tile: (u32, u32),
        /// The width and height of its part within the file's image
        within: (u32, u32),
    },
}

/// The tile `tile` as an image, one sample colored by `colors` (else grey); None where the file has none
///
/// # Errors
///
/// The file or the tile could not be read, or is of a compression not read
pub async fn image<F: Fetch<Body: IntoBytes>>(
    fetch: &F,
    tile: &CogTile<'_>,
    colors: Option<&Colors>,
    priority: Priority,
) -> Result<Option<Image>, FetchError> {
    Ok(read(fetch, tile, priority).await?.map(|(cog, read)| match read {
        Read::Encoded(bytes, tile, within) => Image::Encoded { bytes, tile, within },
        Read::Samples(samples, size, within) => Image::Pixels(cog.rgba(&samples, size, within, colors), within),
    }))
}

/// The values of tile `tile` within the image (its first sample, NaN where there is no data) and their width and
/// height; None where the file has none
///
/// # Errors
///
/// The file or the tile could not be read, or its tiles are images (JPEG, WebP) rather than values
pub async fn values<F: Fetch<Body: IntoBytes>>(
    fetch: &F,
    tile: &CogTile<'_>,
    priority: Priority,
) -> Result<Option<(Vec<f32>, (u32, u32))>, FetchError> {
    match read(fetch, tile, priority).await? {
        None => Ok(None),
        Some((_, Read::Encoded(..))) => Err(FetchError::Unreadable(
            "a COG of images (JPEG, WebP) has no values".to_owned(),
        )),
        Some((cog, Read::Samples(samples, size, within))) => Ok(Some((cog.values(&samples, size, within), within))),
    }
}

/// Tiles read for the range of a file's values at most: a file without overviews has thousands
const RANGE_TILES: u32 = 16;

/// The least and greatest values of the coarsest level of the COG at `url` (of `RANGE_TILES` of its tiles, evenly
/// spread, when it has more), for the grey a COG of one sample is colored with by default; None if it has no value
///
/// # Errors
///
/// The file or a tile could not be read
pub async fn value_range<F: Fetch<Body: IntoBytes>>(fetch: &F, url: &str) -> Result<Option<(f64, f64)>, FetchError> {
    let cog = open(fetch, url, Priority::High).await?;
    let level = cog.levels.len() - 1;
    let (across, _) = cog.levels[level].across();
    // Those the file lists: its width and height may announce more
    let count = if across > 0 {
        u32::try_from(cog.levels[level].counts.len()).unwrap_or(u32::MAX)
    } else {
        0
    };
    let read = count.min(RANGE_TILES);
    let tiles = futures_util::future::try_join_all((0..read).map(async |i| {
        // The middle of each of `read` equal runs of tiles
        let index = (u64::from(2 * i + 1) * u64::from(count) / u64::from(2 * read)) as u32;
        let tile = CogTile {
            file: url,
            position: (level, index % across, index / across),
        };

        values(fetch, &tile, Priority::High).await
    }))
    .await?;
    let range = tiles
        .iter()
        .flatten()
        .flat_map(|(values, _)| values.iter())
        .filter(|value| !value.is_nan())
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(least, greatest), &value| {
            (least.min(f64::from(value)), greatest.max(f64::from(value)))
        });

    Ok((range.0 <= range.1).then_some(range))
}

/// The values of a source tile within its file's image, with their width and height
pub type TileValues = (Rc<[f32]>, (u32, u32));

/// The mosaic of values of a plan: each source tile's values (`tiles`, in the order of `plan.sources`, with their
/// width and height; None for a tile the file has not) at its place, NaN elsewhere
#[must_use]
pub fn values_mosaic(plan: &Plan, tiles: &[Option<TileValues>]) -> Vec<f32> {
    let (width, height) = (plan.width as usize, plan.height as usize);
    let mut mosaic = vec![f32::NAN; width * height];

    for (source, tile) in plan.sources.iter().zip(tiles) {
        let Some((values, (w, h))) = tile else { continue };
        let (x, y, w) = (source.x as usize, source.y as usize, *w as usize);

        for row in 0..(*h as usize).min(height.saturating_sub(y)) {
            let kept = w.min(width.saturating_sub(x));

            mosaic[(y + row) * width + x..][..kept].copy_from_slice(&values[row * w..][..kept]);
        }
    }

    mosaic
}

/// The values of a `size` × `size` tile sampled from a mosaic of `width` × `height` values through the mesh of its
/// plan (`Plan::mesh`), as the GPU samples the colors: bilinear in the mesh's cell, then bilinear between the values
/// there, NaN where there are none
#[must_use]
pub fn resample_values(source: &[f32], (width, height): (usize, usize), mesh: &[f32], size: usize) -> Vec<f32> {
    let mut out = vec![f32::NAN; size * size];
    let cell = size as f64 / CELLS as f64;
    let stride = CELLS + 1;

    for row in 0..size {
        let fy = (row as f64 + 0.5) / cell;
        let j = (fy as usize).min(CELLS - 1);
        let ty = fy - j as f64;

        for col in 0..size {
            let fx = (col as f64 + 0.5) / cell;
            let i = (fx as usize).min(CELLS - 1);
            let tx = fx - i as f64;
            let a = 2 * (j * stride + i);
            let b = a + 2 * stride;
            let weights = [(1.0 - tx) * (1.0 - ty), tx * (1.0 - ty), (1.0 - tx) * ty, tx * ty];
            let at = |k: usize| {
                weights[0] * f64::from(mesh[a + k])
                    + weights[1] * f64::from(mesh[a + 2 + k])
                    + weights[2] * f64::from(mesh[b + k])
                    + weights[3] * f64::from(mesh[b + 2 + k])
                    - 0.5
            };
            let (sx, sy) = (at(0), at(1));

            // Outside the mosaic, or a point of the mesh the CRS has not (NaN)
            if !(sx > -1.0 && sy > -1.0 && sx < width as f64 && sy < height as f64) {
                continue;
            }

            let (x0, y0) = (sx.floor(), sy.floor());
            let (kx, ky) = (sx - x0, sy - y0);
            let (mut sum, mut weight) = (0.0, 0.0);

            for k in 0..4 {
                let x = (x0 as i64 + (k & 1)).clamp(0, width as i64 - 1) as usize;
                let y = (y0 as i64 + (k >> 1)).clamp(0, height as i64 - 1) as usize;
                let value = f64::from(source[y * width + x]);
                let w = (if k & 1 == 1 { kx } else { 1.0 - kx }) * (if k >> 1 == 1 { ky } else { 1.0 - ky });

                if value.is_nan() || w <= 0.0 {
                    continue;
                }
                sum += w * value;
                weight += w;
            }
            if weight > 0.0 {
                out[row * size + col] = (sum / weight) as f32;
            }
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use isard_geodesy::crs::Crs;

    #[test]
    fn a_tile_url_names_its_file_and_its_position() {
        let url = "cog://https://example.org/a/dem.tif?token=1/2/3/4";

        assert_eq!(
            CogTile::of_url(url),
            Some(CogTile {
                file: "https://example.org/a/dem.tif?token=1",
                position: (2, 3, 4)
            })
        );
        assert_eq!(
            template("https://example.org/dem.tif"),
            "cog://https://example.org/dem.tif/{z}/{x}/{y}"
        );
        assert_eq!(CogTile::of_url("pmtiles://a/1/2/3"), None);
        assert!(is_cog("https://example.org/dem.TIFF?x=1") && is_cog("a.tif") && !is_cog("a.tif.png"));
    }

    #[test]
    fn the_bounds_of_a_lambert_93_box_are_its_longitudes_and_latitudes() {
        let mut crs = Crs::from_epsg(2154).expect("Lambert-93 is built in");
        // 3 km by 2 km south of Paris
        let [west, south, east, north] =
            lon_lat_bounds([650_000.0, 6_858_000.0, 653_000.0, 6_860_000.0], &mut crs).expect("bounds");

        assert!(
            (2.31..2.33).contains(&west) && (2.35..2.37).contains(&east),
            "{west} {east}"
        );
        assert!(
            (48.81..48.83).contains(&south) && (48.83..48.85).contains(&north),
            "{south} {north}"
        );
        assert!(((east - west) - 0.041).abs() < 0.002 && ((north - south) - 0.018).abs() < 0.002);
    }

    /// A COG of one tile of 8-bit samples decoded as `decoding` says
    fn cog(decoding: Decoding) -> Cog {
        Cog {
            levels: Vec::new(),
            decoding,
            epsg: None,
            origin: [0.0; 2],
            resolution: [1.0; 2],
            no_data: Some(9.0),
        }
    }

    #[test]
    fn a_palette_s_indices_take_its_colors_and_a_white_zero_is_white() {
        let decoding = Decoding {
            compression: 1,
            predictor: 1,
            bits: 8,
            format: SampleFormat::Unsigned,
            samples: 1,
            alpha: None,
            premultiplied: false,
            photometric: photometric::PALETTE,
            palette: Some(vec![[1, 2, 3], [40, 50, 60]]),
            little: true,
            jpeg_tables: None,
        };
        // An index past the palette, and no data, are transparent
        let samples = Samples::U8(vec![1, 0, 200, 9]);
        let rgba = |decoding: Decoding| cog(decoding).rgba(&samples, (4, 1), (4, 1), None);

        assert_eq!(
            rgba(decoding.clone()),
            [40, 50, 60, 255, 1, 2, 3, 255, 0, 0, 0, 0, 0, 0, 0, 0]
        );
        assert!(!cog(decoding.clone()).takes_colors());

        let white_is_zero = Decoding {
            photometric: photometric::WHITE_IS_ZERO,
            palette: None,
            ..decoding
        };

        assert_eq!(
            rgba(white_is_zero),
            [254, 254, 254, 255, 255, 255, 255, 255, 55, 55, 55, 255, 0, 0, 0, 0]
        );
    }

    #[test]
    fn an_associated_alpha_is_taken_out_of_the_colors() {
        let decoding = Decoding {
            compression: 1,
            predictor: 1,
            bits: 8,
            format: SampleFormat::Unsigned,
            samples: 4,
            alpha: Some(3),
            premultiplied: true,
            photometric: photometric::RGB,
            palette: None,
            little: true,
            jpeg_tables: None,
        };
        // A white at half opacity, one fully transparent
        let samples = Samples::U8(vec![128, 128, 64, 128, 0, 0, 0, 0]);
        let straight = Decoding {
            premultiplied: false,
            ..decoding.clone()
        };

        assert_eq!(
            cog(decoding).rgba(&samples, (2, 1), (2, 1), None),
            [255, 255, 127, 128, 0, 0, 0, 0]
        );
        assert_eq!(
            cog(straight).rgba(&samples, (2, 1), (2, 1), None)[..4],
            [128, 128, 64, 128]
        );
    }

    #[test]
    fn values_are_sampled_through_the_mesh_and_missing_ones_left_out() {
        // A mosaic of 4 × 4 values, the value its column; the mesh maps the tile onto its 2 × 2 middle
        let source: Vec<f32> = (0..16).map(|i| (i % 4) as f32).collect();
        let mesh: Vec<f32> = (0..=CELLS)
            .flat_map(|j| (0..=CELLS).flat_map(move |i| [1.0 + 2.0 * i as f32 / 16.0, 1.0 + 2.0 * j as f32 / 16.0]))
            .collect();
        let out = resample_values(&source, (4, 4), &mesh, 4);

        // Pixel centers at 1.25, 1.75, 2.25, 2.75 of the mosaic: the values there, half a pixel back
        assert_eq!(out[..4], [0.75, 1.25, 1.75, 2.25]);

        // A missing value takes no part; all four missing give none
        let mut holed = source.clone();

        holed.iter_mut().step_by(4).for_each(|v| *v = f32::NAN);
        holed[1] = f32::NAN;
        holed[5] = f32::NAN;
        assert_eq!(resample_values(&holed, (4, 4), &mesh, 4)[1], 2.0);
        assert!(resample_values(&[f32::NAN; 16], (4, 4), &mesh, 4)[0].is_nan());
    }

    #[test]
    fn a_mosaic_of_values_places_each_tile_and_leaves_the_rest_empty() {
        use crate::xyz::reprojection::Placed;

        let placed = |x: f64| Placed {
            url: String::new(),
            matrix: Some(0),
            col: 0,
            row: 0,
            x,
            y: 0.0,
            w: 2.0,
            h: 2.0,
        };
        let plan = Plan {
            size: 256.0,
            width: 4.0,
            height: 2.0,
            sources: vec![placed(0.0), placed(2.0)],
            mesh: Vec::new(),
        };
        // The second tile at the image's edge: one pixel across
        let tiles = [None, Some((Rc::from([5.0f32, 6.0]), (1, 2)))];
        let mosaic = values_mosaic(&plan, &tiles);

        assert!(mosaic[0].is_nan() && mosaic[3].is_nan());
        assert_eq!((mosaic[2], mosaic[6]), (5.0, 6.0));
    }

    #[test]
    fn a_ramp_in_any_order_goes_from_its_least_value_to_its_greatest() {
        let range = |values: &[f64]| {
            let colors = Colors::over(values, Vec::new());

            (colors.min, colors.max)
        };

        assert_eq!(range(&[10.0, 0.0]), (0.0, 10.0));
        assert_eq!(range(&[]), (0.0, 1.0));
    }

    #[test]
    fn a_box_round_the_pole_reaches_it_at_every_longitude() {
        let mut crs = Crs::from_epsg(3413).expect("the Arctic's polar stereographic is built in");
        let [west, south, east, north] = lon_lat_bounds([-3e6, -3e6, 3e6, 3e6], &mut crs).expect("bounds");

        assert_eq!((west, east, north), (-180.0, 180.0, 90.0));
        // PROJ (cct) at a corner, (3 000 000, 3 000 000)
        assert!((south - 52.211_749_904_2).abs() < 1e-6, "{south}");

        // Beside the pole, only what it covers
        let beside = lon_lat_bounds([1e6, -3e6, 3e6, -1e6], &mut crs).expect("bounds");

        assert!(beside[3] < 85.0 && beside[2] - beside[0] < 90.0, "{beside:?}");
    }
}
