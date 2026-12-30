//! TIFF and `BigTIFF` files read in place: the header and the image file directories (their fields as numbers or
//! bytes), read by ranges (the first 64 KiB, where a file laid out for it keeps them, then any array beyond), the
//! tiles of a tiled image, and a tile's bytes into its samples: decompressed (LZW by `weezl`, Deflate by `flate2`;
//! none), the bytes of a big-endian file swapped, its predictor undone (horizontal differencing, floating point).
//! A JPEG or WebP tile is an image for the platform's decoder (`Decoding::encoded_image`).
//!
//! What the fields mean for a map (a `GeoTIFF`'s keys, its pixels' place) is read in the domain
//! (`isard_layers::xyz::cog`), from `Directory::numbers` and `Directory::text`.
//!
//! The `tiff` crate reads a whole file through `Read + Seek` and keeps the decoding of one chunk's bytes to itself: it
//! cannot read a remote file's head by ranges nor decode a tile fetched alone, so the directories are read here; a
//! test compares every tile's samples with what it decodes (`tests/tiff_reference.rs`).

use super::bytes::ReadBytes;
use isard_data::bounds;
use std::cell::Cell;
use std::collections::HashMap;
use std::io::Read;

/// The bytes read first: a file laid out for range requests keeps its directories before its tiles
const HEAD: u64 = 64 * 1024;

/// The most directories read of a file (the full image, its overviews and their masks)
const DIRECTORIES: usize = 64;

/// The most fields of a directory: each has a tag of 16 bits of its own
const FIELDS: u64 = 1 << 16;

/// The most bytes read for the fields of a file's directories in all. The largest are a level's tile offsets and byte
/// counts, 16 bytes a tile: 128 MB are those of eight million tiles, an image 1.4 million pixels a side in tiles of
/// 512. A damaged count would otherwise ask for the rest of the file, tens of gigabytes
const FIELD_BYTES: u64 = 128 << 20;

/// The tags of the fields read here
#[expect(missing_docs, reason = "each is the field of its name")]
pub mod tag {
    pub const SUBFILE_TYPE: u16 = 254;
    pub const WIDTH: u16 = 256;
    pub const HEIGHT: u16 = 257;
    pub const BITS: u16 = 258;
    pub const COMPRESSION: u16 = 259;
    pub const PHOTOMETRIC: u16 = 262;
    pub const STRIP_OFFSETS: u16 = 273;
    pub const SAMPLES: u16 = 277;
    pub const ROWS_PER_STRIP: u16 = 278;
    pub const STRIP_COUNTS: u16 = 279;
    pub const PLANAR: u16 = 284;
    pub const PREDICTOR: u16 = 317;
    pub const COLOR_MAP: u16 = 320;
    pub const TILE_WIDTH: u16 = 322;
    pub const TILE_HEIGHT: u16 = 323;
    pub const TILE_OFFSETS: u16 = 324;
    pub const TILE_COUNTS: u16 = 325;
    pub const EXTRA_SAMPLES: u16 = 338;
    pub const SAMPLE_FORMAT: u16 = 339;
    pub const JPEG_TABLES: u16 = 347;
    // `GeoTIFF`'s: where the image is
    pub const PIXEL_SCALE: u16 = 33550;
    pub const TIEPOINT: u16 = 33922;
    pub const TRANSFORMATION: u16 = 34264;
    pub const GEO_KEYS: u16 = 34735;
    /// GDAL's value of no data, as text
    pub const NO_DATA: u16 = 42113;

    /// The fields read: those above
    pub const READ: [u16; 25] = [
        SUBFILE_TYPE,
        WIDTH,
        HEIGHT,
        BITS,
        COMPRESSION,
        PHOTOMETRIC,
        STRIP_OFFSETS,
        SAMPLES,
        ROWS_PER_STRIP,
        STRIP_COUNTS,
        PLANAR,
        PREDICTOR,
        COLOR_MAP,
        TILE_WIDTH,
        TILE_HEIGHT,
        TILE_OFFSETS,
        TILE_COUNTS,
        EXTRA_SAMPLES,
        SAMPLE_FORMAT,
        JPEG_TABLES,
        PIXEL_SCALE,
        TIEPOINT,
        TRANSFORMATION,
        GEO_KEYS,
        NO_DATA,
    ];
}

/// `ExtraSamples`' code of an alpha the colors are multiplied by
const ASSOCIATED_ALPHA: f64 = 1.0;
/// `ExtraSamples`' code of an alpha apart from the colors
const UNASSOCIATED_ALPHA: f64 = 2.0;

/// TIFF's codes of the compressions read
pub mod compression {
    /// Stored as they are
    pub const NONE: u16 = 1;
    /// LZW
    pub const LZW: u16 = 5;
    /// JPEG: a tile is an image
    pub const JPEG: u16 = 7;
    /// Deflate (zlib)
    pub const DEFLATE: u16 = 8;
    /// Deflate under its former code
    pub const DEFLATE_OLD: u16 = 32946;
    /// WebP: a tile is an image
    pub const WEBP: u16 = 50001;

    /// Whether a tile is an image the platform decodes, rather than samples
    pub(super) const fn is_image(compression: u16) -> bool {
        matches!(compression, JPEG | WEBP)
    }
}

/// TIFF's codes of the photometric interpretations read (JPEG and WebP tiles aside, whose decoder knows their colors)
pub mod photometric {
    /// Grey, 0 the lightest
    pub const WHITE_IS_ZERO: u16 = 0;
    /// Grey, or values: 0 the darkest
    pub const BLACK_IS_ZERO: u16 = 1;
    /// Red, green and blue
    pub const RGB: u16 = 2;
    /// An index into the file's color map
    pub const PALETTE: u16 = 3;
}

/// A field of a directory
#[derive(Clone, Debug, PartialEq)]
enum Field {
    /// The values of a field of numbers (rationals divided)
    Numbers(Vec<f64>),
    /// The bytes of a field of bytes or text
    Bytes(Vec<u8>),
}

/// An image file directory: the fields of one image of the file (the full image, an overview, a mask)
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Directory {
    fields: HashMap<u16, Field>,
}

/// A TIFF file's directories, in the file's order (the full image first)
#[derive(Clone, Debug, PartialEq)]
pub struct Tiff {
    /// Whether its numbers, and its samples, are little-endian
    pub little: bool,
    /// Its images: the full one, then its overviews and their masks
    pub directories: Vec<Directory>,
}

/// The tiles of a tiled image
#[derive(Clone, Debug, PartialEq)]
pub struct Tiles {
    /// The image's width and height (pixels)
    pub size: (u32, u32),
    /// A tile's width and height (pixels); those at the right and bottom edges go beyond the image
    pub tile: (u32, u32),
    /// Where each tile's bytes are in the file, rows of tiles from the top
    pub offsets: Vec<u64>,
    /// How many bytes each tile has; 0 for a tile left out
    pub counts: Vec<u64>,
}

/// How samples are stored
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SampleFormat {
    /// Unsigned integers
    Unsigned,
    /// Signed integers
    Signed,
    /// IEEE floating point numbers
    Float,
}

/// How an image's tiles are decoded
#[derive(Clone, Debug, PartialEq)]
pub struct Decoding {
    /// TIFF's code (`compression`)
    pub compression: u16,
    /// 1 none, 2 horizontal differencing, 3 floating point
    pub predictor: u16,
    /// Bits of a sample: 8, 16 or 32 for integers, 32 or 64 for floating point numbers
    pub bits: u8,
    /// How a sample's bits are read
    pub format: SampleFormat,
    /// Samples a pixel, interleaved
    pub samples: usize,
    /// Which of a pixel's samples is its alpha, when the file says one is
    pub alpha: Option<usize>,
    /// Its colors are multiplied by its alpha (`ExtraSamples` 1, an associated alpha)
    pub premultiplied: bool,
    /// TIFF's code of what the samples are (`photometric`); that of a tile that is an image, whatever it is
    pub photometric: u16,
    /// The colors of a palette's image, red, green and blue, by sample value; None for another image
    pub palette: Option<Vec<[u8; 3]>>,
    /// The tiles' samples are little-endian
    pub little: bool,
    /// The JPEG tables the tiles share
    pub jpeg_tables: Option<Vec<u8>>,
}

/// A tile's samples as the file stores them, interleaved
#[derive(Clone, Debug, PartialEq)]
pub enum Samples {
    /// Bytes
    U8(Vec<u8>),
    /// Signed bytes
    I8(Vec<i8>),
    /// Unsigned integers of 16 bits
    U16(Vec<u16>),
    /// Signed integers of 16 bits
    I16(Vec<i16>),
    /// Unsigned integers of 32 bits
    U32(Vec<u32>),
    /// Signed integers of 32 bits
    I32(Vec<i32>),
    /// Floats
    F32(Vec<f32>),
    /// Doubles
    F64(Vec<f64>),
}

impl Samples {
    /// Sample `i` as a number
    #[must_use]
    pub fn get(&self, i: usize) -> f64 {
        match self {
            Self::U8(v) => f64::from(v[i]),
            Self::I8(v) => f64::from(v[i]),
            Self::U16(v) => f64::from(v[i]),
            Self::I16(v) => f64::from(v[i]),
            Self::U32(v) => f64::from(v[i]),
            Self::I32(v) => f64::from(v[i]),
            Self::F32(v) => f64::from(v[i]),
            Self::F64(v) => v[i],
        }
    }

    /// How many samples
    #[must_use]
    pub fn len(&self) -> usize {
        match self {
            Self::U8(v) => v.len(),
            Self::I8(v) => v.len(),
            Self::U16(v) => v.len(),
            Self::I16(v) => v.len(),
            Self::U32(v) => v.len(),
            Self::I32(v) => v.len(),
            Self::F32(v) => v.len(),
            Self::F64(v) => v.len(),
        }
    }

    /// Whether there is none
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl Directory {
    /// The numbers of field `tag`; none for a field absent, or of bytes or text
    #[must_use]
    pub fn numbers(&self, tag: u16) -> &[f64] {
        match self.fields.get(&tag) {
            Some(Field::Numbers(numbers)) => numbers,
            _ => &[],
        }
    }

    /// The first number of field `tag`, else `fallback`
    #[must_use]
    pub fn first(&self, tag: u16, fallback: f64) -> f64 {
        self.numbers(tag).first().copied().unwrap_or(fallback)
    }

    /// The bytes of field `tag`, of bytes or text
    #[must_use]
    pub fn bytes(&self, tag: u16) -> Option<&[u8]> {
        match self.fields.get(&tag) {
            Some(Field::Bytes(bytes)) => Some(bytes),
            _ => None,
        }
    }

    /// The text of field `tag` (ASCII), its final NULs left out
    #[must_use]
    pub fn text(&self, tag: u16) -> Option<String> {
        let bytes = self.bytes(tag)?;
        let end = bytes.iter().rposition(|&b| b != 0).map_or(0, |last| last + 1);

        Some(String::from_utf8_lossy(&bytes[..end]).into_owned())
    }

    /// Whether the image is a reduced one of the file's full image and no mask (an overview)
    #[must_use]
    pub fn is_overview(&self) -> bool {
        // Bit 1: reduced, bit 4: a mask
        self.first(tag::SUBFILE_TYPE, 0.0) as u32 & 5 == 1
    }

    /// The image's tiles; None for a striped image
    #[must_use]
    pub fn tiles(&self) -> Option<Tiles> {
        let tile = (
            self.first(tag::TILE_WIDTH, 0.0) as u32,
            self.first(tag::TILE_HEIGHT, 0.0) as u32,
        );

        if tile.0 == 0 || tile.1 == 0 {
            return None;
        }

        let whole = |tag| self.numbers(tag).iter().map(|&n| n as u64).collect();

        Some(Tiles {
            size: (self.first(tag::WIDTH, 0.0) as u32, self.first(tag::HEIGHT, 0.0) as u32),
            tile,
            offsets: whole(tag::TILE_OFFSETS),
            counts: whole(tag::TILE_COUNTS),
        })
    }

    /// The image's tiles, or its strips as tiles of its width; None for an image without either
    #[must_use]
    pub fn tiles_or_strips(&self) -> Option<Tiles> {
        let (width, height) = (self.first(tag::WIDTH, 0.0) as u32, self.first(tag::HEIGHT, 0.0) as u32);
        // Without the rows of a strip, a single one
        let rows = (self.first(tag::ROWS_PER_STRIP, f64::from(height)) as u32).min(height);
        let whole = |tag| self.numbers(tag).iter().map(|&n| n as u64).collect();

        self.tiles().or_else(|| {
            (width > 0 && rows > 0).then(|| Tiles {
                size: (width, height),
                tile: (width, rows),
                offsets: whole(tag::STRIP_OFFSETS),
                counts: whole(tag::STRIP_COUNTS),
            })
        })
    }

    /// The colors of the values of `bits` bits of an image with a palette: the color map holds every value's red, then
    /// their greens, then their blues, of 16 bits each
    fn palette(&self, bits: u8) -> Result<Vec<[u8; 3]>, String> {
        let map = self.numbers(tag::COLOR_MAP);
        let colors = 1_usize << bits.min(16);

        if map.len() != 3 * colors {
            return Err("a TIFF without the color map of its palette".to_owned());
        }

        // Some writers give channels of 8 bits: no value is then past 255 (as libtiff's tools tell them)
        let full_channels = map.iter().any(|&channel| channel > 255.0);
        let byte = |channel: f64| (channel as u16 >> if full_channels { 8 } else { 0 }) as u8;

        Ok((0..colors)
            .map(|value| [0, 1, 2].map(|channel| byte(map[channel * colors + value])))
            .collect())
    }

    /// How the image's tiles are decoded, in a file whose numbers are `little`-endian or not
    ///
    /// # Errors
    ///
    /// Samples in separate planes, of a size not read, or of colors not read (CMYK, `YCbCr` out of a JPEG image…)
    pub fn decoding(&self, little: bool) -> Result<Decoding, String> {
        if self.first(tag::PLANAR, 1.0) as u32 != 1 {
            return Err("a TIFF of separate planes is not read".to_owned());
        }

        let bits = self.first(tag::BITS, 8.0) as u8;

        let format = match self.first(tag::SAMPLE_FORMAT, 1.0) as u32 {
            2 => SampleFormat::Signed,
            3 => SampleFormat::Float,
            // 4: undefined, read as the numbers they most likely are
            1 | 4 => SampleFormat::Unsigned,
            // 5 and 6: complex numbers
            other => return Err(format!("a TIFF of sample format {other} is not read")),
        };
        let (sizes, numbers): (&[u8], _) = match format {
            SampleFormat::Float => (&[32, 64], "floating point numbers"),
            SampleFormat::Signed | SampleFormat::Unsigned => (&[8, 16, 32], "integers"),
        };

        if !sizes.contains(&bits) {
            return Err(format!("a TIFF of {numbers} of {bits} bits is not read"));
        }

        // The extra samples come last. One left unspecified, or not said, is a band like another (a near infrared)
        let samples = (self.first(tag::SAMPLES, 1.0) as usize).max(1);
        let extra = self.numbers(tag::EXTRA_SAMPLES);
        let alpha_at = extra
            .iter()
            .position(|&kind| kind == ASSOCIATED_ALPHA || kind == UNASSOCIATED_ALPHA);
        let premultiplied = alpha_at.is_some_and(|at| extra[at] == ASSOCIATED_ALPHA);
        let alpha = alpha_at.and_then(|at| Some(samples.checked_sub(extra.len())? + at));

        let compression = self.first(tag::COMPRESSION, 1.0) as u16;
        let photometric = self.first(tag::PHOTOMETRIC, 1.0) as u16;
        let palette = match photometric {
            _ if compression::is_image(compression) => None,
            photometric::WHITE_IS_ZERO | photometric::BLACK_IS_ZERO | photometric::RGB => None,
            photometric::PALETTE => Some(self.palette(bits)?),
            other => {
                return Err(format!(
                    "a TIFF of photometric interpretation {other} is not read (grey, RGB, a palette)"
                ));
            }
        };

        Ok(Decoding {
            compression,
            predictor: self.first(tag::PREDICTOR, 1.0) as u16,
            bits,
            format,
            samples,
            alpha,
            premultiplied,
            photometric,
            palette,
            little,
            jpeg_tables: self.bytes(tag::JPEG_TABLES).map(<[u8]>::to_vec),
        })
    }
}

impl Tiles {
    /// Tiles across and down
    #[must_use]
    pub fn across(&self) -> (u32, u32) {
        (self.size.0.div_ceil(self.tile.0), self.size.1.div_ceil(self.tile.1))
    }

    /// Where the bytes of tile `col`, `row` are (offset, length) and its pixels within the image (those of a tile at
    /// the right or bottom edge are fewer than a tile's); None outside the image or for a tile left out
    #[must_use]
    pub fn tile(&self, col: u32, row: u32) -> Option<((u64, u64), (u32, u32))> {
        let (across, down) = self.across();

        if col >= across || row >= down {
            return None;
        }

        let index = usize::try_from(u64::from(row) * u64::from(across) + u64::from(col)).ok()?;
        let length = self.counts.get(index).copied().filter(|&length| length > 0)?;
        let within = (
            self.tile.0.min(self.size.0 - col * self.tile.0),
            self.tile.1.min(self.size.1 - row * self.tile.1),
        );

        Some(((*self.offsets.get(index)?, length), within))
    }
}

/// The bytes of a file: those of its head read once, the others by a range each
#[expect(clippy::struct_field_names, reason = "the bytes read first are the head of the file")]
struct Head<'a, R> {
    file: &'a R,
    head: Vec<u8>,
    /// Bytes the fields may still take, of `FIELD_BYTES`
    left: Cell<u64>,
}

impl<R: ReadBytes> Head<'_, R> {
    async fn read(&self, offset: u64, length: u64) -> Result<Vec<u8>, String> {
        let end = offset.checked_add(length).ok_or("a TIFF cut short")?;
        let within = usize::try_from(end).ok().filter(|&end| end <= self.head.len());
        let bytes = match within {
            Some(end) => self.head[offset as usize..end].to_vec(),
            None => self.file.read_bytes(offset, length).await?,
        };

        if (bytes.len() as u64) < length {
            return Err("a TIFF cut short".to_owned());
        }

        Ok(bytes)
    }

    /// The bytes of the `count` values of `size` bytes each of a field, at `offset`
    async fn field(&self, offset: u64, count: u64, size: u64) -> Result<Vec<u8>, String> {
        let length = count.checked_mul(size);
        let left = length.and_then(|length| self.left.get().checked_sub(length));

        self.left.set(left.ok_or("a TIFF whose fields are too large")?);

        self.read(offset, count * size).await
    }
}

/// Numbers of the file's byte order
#[derive(Clone, Copy)]
struct Order {
    little: bool,
    /// `BigTIFF`: offsets and counts of 8 bytes
    big: bool,
}

impl Order {
    fn u16(self, bytes: &[u8], at: usize) -> u16 {
        let b = [bytes[at], bytes[at + 1]];

        if self.little {
            u16::from_le_bytes(b)
        } else {
            u16::from_be_bytes(b)
        }
    }

    fn u32(self, bytes: &[u8], at: usize) -> u32 {
        let b = [bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]];

        if self.little {
            u32::from_le_bytes(b)
        } else {
            u32::from_be_bytes(b)
        }
    }

    fn u64(self, bytes: &[u8], at: usize) -> u64 {
        let mut b = [0; 8];

        b.copy_from_slice(&bytes[at..at + 8]);
        if self.little {
            u64::from_le_bytes(b)
        } else {
            u64::from_be_bytes(b)
        }
    }

    /// An offset or a count: 8 bytes in a `BigTIFF`, else 4
    fn word(self, bytes: &[u8], at: usize) -> u64 {
        if self.big {
            self.u64(bytes, at)
        } else {
            u64::from(self.u32(bytes, at))
        }
    }

    /// A number of field type `kind` at `at`
    fn value(self, bytes: &[u8], at: usize, kind: u16) -> f64 {
        match kind {
            3 => f64::from(self.u16(bytes, at)),
            4 => f64::from(self.u32(bytes, at)),
            5 => f64::from(self.u32(bytes, at)) / f64::from(self.u32(bytes, at + 4)),
            6 => f64::from(bytes[at] as i8),
            8 => f64::from(self.u16(bytes, at) as i16),
            9 => f64::from(self.u32(bytes, at) as i32),
            10 => f64::from(self.u32(bytes, at) as i32) / f64::from(self.u32(bytes, at + 4) as i32),
            11 => f64::from(f32::from_bits(self.u32(bytes, at))),
            12 => f64::from_bits(self.u64(bytes, at)),
            16 | 18 => self.u64(bytes, at) as f64,
            17 => self.u64(bytes, at) as i64 as f64,
            _ => f64::from(bytes[at]),
        }
    }
}

/// Bytes of a value of each TIFF field type; None for a type unknown
fn size_of(kind: u16) -> Option<u64> {
    match kind {
        1 | 2 | 6 | 7 => Some(1),
        3 | 8 => Some(2),
        4 | 9 | 11 => Some(4),
        5 | 10 | 12 | 16 | 17 | 18 => Some(8),
        _ => None,
    }
}

/// The directory at `offset` and the offset of the next (0: none)
async fn directory<R: ReadBytes>(head: &Head<'_, R>, offset: u64, order: Order) -> Result<(Directory, u64), String> {
    let (count_size, entry_size) = if order.big { (8, 20) } else { (2, 12) };
    let count_bytes = head.read(offset, count_size).await?;
    let count = if order.big {
        order.u64(&count_bytes, 0)
    } else {
        u64::from(order.u16(&count_bytes, 0))
    };

    if count > FIELDS {
        return Err(format!("a TIFF directory of {count} fields"));
    }

    let entries_size = count * entry_size;
    // What an entry holds itself, and the size of an offset
    let entry_bytes: u64 = if order.big { 8 } else { 4 };
    let entries = head.read(offset + count_size, entries_size + entry_bytes).await?;
    // The fields of use read together: those beyond the head (a large image's tile offsets) are a range request each
    let of_a_read_tag = (0..count as usize)
        .map(|i| i * entry_size as usize)
        .filter(|&at| tag::READ.contains(&order.u16(&entries, at)));
    let fields = futures_util::future::try_join_all(of_a_read_tag.map(async |at| {
        let (tag, kind) = (order.u16(&entries, at), order.u16(&entries, at + 2));
        let n = order.word(&entries, at + 4);
        let Some(size) = size_of(kind) else {
            return Ok::<_, String>(None);
        };
        let value_at = at + if order.big { 12 } else { 8 };
        // A value that fits the entry is in it, else the entry gives where it is
        let inline = n <= entry_bytes / size;
        let values = if inline {
            entries[value_at..value_at + (n * size) as usize].to_vec()
        } else {
            head.field(order.word(&entries, value_at), n, size).await?
        };
        let field = if matches!(kind, 1 | 2 | 7) {
            Field::Bytes(values)
        } else {
            Field::Numbers(
                (0..n as usize)
                    .map(|k| order.value(&values, k * size as usize, kind))
                    .collect(),
            )
        };

        Ok(Some((tag, field)))
    }))
    .await?
    .into_iter()
    .flatten()
    .collect();

    Ok((Directory { fields }, order.word(&entries, entries_size as usize)))
}

/// The directories of the TIFF file `file`
///
/// # Errors
///
/// The file could not be read, is no TIFF, or is cut short
pub async fn read<R: ReadBytes>(file: &R) -> Result<Tiff, String> {
    let head = Head {
        file,
        head: file.read_bytes(0, HEAD).await?,
        left: Cell::new(FIELD_BYTES),
    };
    let start = &head.head;
    let little = match start.get(..2) {
        Some(b"II") => true,
        Some(b"MM") => false,
        _ => return Err("no TIFF".to_owned()),
    };

    if start.len() < 16 {
        return Err("a TIFF cut short".to_owned());
    }

    let big = match (Order { little, big: false }).u16(start, 2) {
        42 => false,
        43 => true,
        _ => return Err("no TIFF".to_owned()),
    };
    let order = Order { little, big };
    let mut offset = if big {
        order.u64(start, 8)
    } else {
        u64::from(order.u32(start, 4))
    };
    let mut directories = Vec::new();

    while offset != 0 && directories.len() < DIRECTORIES {
        let (found, next) = directory(&head, offset, order).await?;

        directories.push(found);
        offset = next;
    }

    Ok(Tiff { little, directories })
}

impl Decoding {
    /// Whether a tile is an image the platform decodes (JPEG, WebP) rather than samples
    #[must_use]
    pub fn is_encoded_image(&self) -> bool {
        compression::is_image(self.compression)
    }

    /// A tile's bytes as the image a platform's decoder reads: a JPEG tile with the tables its file's tiles share, a
    /// WebP tile as it is; None for a tile of samples
    #[must_use]
    pub fn encoded_image(&self, tile: &[u8]) -> Option<Vec<u8>> {
        match (self.compression, &self.jpeg_tables) {
            // The tables (from their start of image to before their end of image), then the tile's own markers (after
            // its start of image)
            (compression::JPEG, Some(tables)) if tables.len() >= 2 && tile.len() >= 2 => {
                Some([&tables[..tables.len() - 2], &tile[2..]].concat())
            }
            (compression::JPEG | compression::WEBP, _) => Some(tile.to_vec()),
            _ => None,
        }
    }

    /// The samples of a tile of `width` × `height` pixels from its bytes in the file: decompressed, the bytes of a
    /// big-endian file swapped, the predictor undone. A tile cut short is zero past its end, one that goes on past its
    /// pixels is read up to them
    ///
    /// # Errors
    ///
    /// A compression not read (JPEG and WebP are images: `encoded_image`), bytes that are not of it, or a tile too
    /// large (`bounds`)
    pub fn samples(&self, tile: &[u8], width: usize, height: usize) -> Result<Samples, String> {
        let size = usize::from(self.bits / 8);
        let length = bounds::decoded_size(&[width, height, self.samples, size])
            .map_err(|error| format!("a TIFF tile: {error}"))?;
        let mut bytes = match self.compression {
            compression::NONE => tile.to_vec(),
            compression::LZW => unlzw(tile, length)?,
            compression::DEFLATE | compression::DEFLATE_OLD => {
                let mut out = Vec::with_capacity(length);

                flate2::read::ZlibDecoder::new(tile)
                    .take(length as u64)
                    .read_to_end(&mut out)
                    .map_err(|error| format!("a TIFF tile's Deflate: {error}"))?;
                out
            }
            other => {
                return Err(format!(
                    "a TIFF of compression {other} is not read (none, LZW, Deflate, JPEG, WebP)"
                ));
            }
        };

        bytes.resize(length, 0);

        let row = width * self.samples;

        if self.predictor == 3 {
            bytes = undo_float_predictor(&mut bytes, row, size, self.samples);
        } else if !self.little && size > 1 {
            bytes.chunks_exact_mut(size).for_each(<[u8]>::reverse);
        }

        let differenced = self.predictor == 2;
        let step = self.samples;

        // The bytes are little-endian from here. The differencing wraps, as the integers of its size do
        Ok(match (self.format, size) {
            // Floats differenced are so by their bits, taken as integers (libtiff's `horDiff32` and `horDiff64`)
            (SampleFormat::Float, 8) if differenced => Samples::F64(
                summed(numbers(&bytes, u64::from_le_bytes), true, row, step)
                    .into_iter()
                    .map(f64::from_bits)
                    .collect(),
            ),
            (SampleFormat::Float, _) if differenced => Samples::F32(
                summed(numbers(&bytes, u32::from_le_bytes), true, row, step)
                    .into_iter()
                    .map(f32::from_bits)
                    .collect(),
            ),
            (SampleFormat::Float, 8) => Samples::F64(numbers(&bytes, f64::from_le_bytes)),
            (SampleFormat::Float, _) => Samples::F32(numbers(&bytes, f32::from_le_bytes)),
            (SampleFormat::Signed, 1) => {
                Samples::I8(summed(numbers(&bytes, i8::from_le_bytes), differenced, row, step))
            }
            (SampleFormat::Signed, 2) => {
                Samples::I16(summed(numbers(&bytes, i16::from_le_bytes), differenced, row, step))
            }
            (SampleFormat::Signed, _) => {
                Samples::I32(summed(numbers(&bytes, i32::from_le_bytes), differenced, row, step))
            }
            (SampleFormat::Unsigned, 1) => Samples::U8(summed(bytes, differenced, row, step)),
            (SampleFormat::Unsigned, 2) => {
                Samples::U16(summed(numbers(&bytes, u16::from_le_bytes), differenced, row, step))
            }
            (SampleFormat::Unsigned, _) => {
                Samples::U32(summed(numbers(&bytes, u32::from_le_bytes), differenced, row, step))
            }
        })
    }
}

/// A tile's LZW decompressed into `length` bytes, zero past its end
fn unlzw(tile: &[u8], length: usize) -> Result<Vec<u8>, String> {
    let mut decoder = weezl::decode::Decoder::with_tiff_size_switch(weezl::BitOrder::Msb, 8);
    let mut out = vec![0; length];
    let (mut read, mut written) = (0, 0);

    while written < length {
        let step = decoder.decode_bytes(&tile[read..], &mut out[written..]);

        read += step.consumed_in;
        written += step.consumed_out;

        match step.status.map_err(|error| format!("a TIFF tile's LZW: {error}"))? {
            weezl::LzwStatus::Ok => {}
            weezl::LzwStatus::Done | weezl::LzwStatus::NoProgress => break,
        }
    }

    Ok(out)
}

/// The numbers of `N` little-endian bytes each
fn numbers<T, const N: usize>(bytes: &[u8], read: fn([u8; N]) -> T) -> Vec<T> {
    bytes.as_chunks::<N>().0.iter().map(|&chunk| read(chunk)).collect()
}

/// An integer that adds wrapping, as horizontal differencing needs
trait Wrapping: Copy {
    fn add(self, other: Self) -> Self;
}

macro_rules! wrapping {
    ($($integer:ty),*) => {$(
        impl Wrapping for $integer {
            fn add(self, other: Self) -> Self {
                self.wrapping_add(other)
            }
        }
    )*};
}

wrapping!(u8, i8, u16, i16, u32, i32, u64);

/// Horizontal differencing undone when `differenced`: in each row of `row` samples, each sample added to the one of
/// the pixel before (`step` samples before)
fn summed<T: Wrapping>(mut samples: Vec<T>, differenced: bool, row: usize, step: usize) -> Vec<T> {
    if differenced && row > 0 {
        for line in samples.chunks_exact_mut(row) {
            for k in step..row {
                line[k] = line[k].add(line[k - step]);
            }
        }
    }

    samples
}

/// The floating point predictor undone, row by row of `row` values of `size` bytes: each byte added to the one `step`
/// (the samples of a pixel) before, as libtiff's `fpAcc` does, then each value's bytes, stored most significant first one plane after another, gathered little-endian
fn undo_float_predictor(bytes: &mut [u8], row: usize, size: usize, step: usize) -> Vec<u8> {
    let mut out = vec![0; bytes.len()];

    if row == 0 {
        return out;
    }

    for (line, out) in bytes.chunks_exact_mut(row * size).zip(out.chunks_exact_mut(row * size)) {
        for band in 0..step {
            let mut sum = 0u8;

            for byte in line[band..].iter_mut().step_by(step) {
                sum = sum.wrapping_add(*byte);
                *byte = sum;
            }
        }
        for k in 0..row {
            for b in 0..size {
                out[k * size + (size - 1 - b)] = line[b * row + k];
            }
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file in memory
    struct Memory(Vec<u8>);

    impl ReadBytes for Memory {
        #[expect(clippy::unused_async_trait_impl, reason = "answered at once")]
        async fn read_bytes(&self, offset: u64, length: u64) -> Result<Vec<u8>, String> {
            let start = (offset as usize).min(self.0.len());
            let end = (start + length as usize).min(self.0.len());

            Ok(self.0[start..end].to_vec())
        }
    }

    /// A future that never waits, run to its end
    fn now<T>(future: impl Future<Output = T>) -> T {
        let mut future = std::pin::pin!(future);

        match future
            .as_mut()
            .poll(&mut std::task::Context::from_waker(std::task::Waker::noop()))
        {
            std::task::Poll::Ready(value) => value,
            std::task::Poll::Pending => panic!("a read in memory never waits"),
        }
    }

    fn decoding(compression: u16, predictor: u16, bits: u8, format: SampleFormat, little: bool) -> Decoding {
        Decoding {
            compression,
            predictor,
            bits,
            format,
            samples: 1,
            alpha: None,
            premultiplied: false,
            photometric: photometric::BLACK_IS_ZERO,
            palette: None,
            little,
            jpeg_tables: None,
        }
    }

    /// A little-endian TIFF of one directory: a 3 × 2 image in one tile of 16 × 16, its width as a short in the
    /// entry, its tile's offset and count as longs, a text field beyond the entries
    fn small() -> Vec<u8> {
        let mut file = vec![b'I', b'I', 42, 0, 8, 0, 0, 0];
        let entry = |tag: u16, kind: u16, n: u32, value: u32| {
            [
                tag.to_le_bytes().as_slice(),
                &kind.to_le_bytes(),
                &n.to_le_bytes(),
                &value.to_le_bytes(),
            ]
            .concat()
        };
        let entries = [
            entry(256, 3, 1, 3),
            entry(257, 3, 1, 2),
            entry(322, 3, 1, 16),
            entry(323, 3, 1, 16),
            entry(324, 4, 1, 200),
            entry(325, 4, 1, 256),
            entry(42113, 2, 6, 100),
        ];

        file.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        for entry in &entries {
            file.extend_from_slice(entry);
        }
        file.extend_from_slice(&0u32.to_le_bytes());
        file.resize(100, 0);
        file.extend_from_slice(b"-9999\0");
        file.resize(456, 7);
        file
    }

    #[test]
    fn a_directory_gives_its_numbers_its_text_and_its_tiles() {
        let tiff = now(read(&Memory(small()))).expect("a TIFF");
        let [directory] = tiff.directories.as_slice() else {
            panic!("one directory");
        };
        let tiles = directory.tiles().expect("tiled");

        assert!(tiff.little);
        assert_eq!(directory.text(42113).as_deref(), Some("-9999"));
        assert_eq!((tiles.size, tiles.tile, tiles.across()), ((3, 2), (16, 16), (1, 1)));
        // The tile at the edge: its pixels within the image only
        assert_eq!(tiles.tile(0, 0), Some(((200, 256), (3, 2))));
        assert_eq!(tiles.tile(1, 0), None);
    }

    #[test]
    fn what_is_no_tiff_or_cut_short_is_an_error() {
        let mut not_tiff = small();

        not_tiff[2] = 41;
        assert_eq!(now(read(&Memory(not_tiff))).err().as_deref(), Some("no TIFF"));

        assert_eq!(
            now(read(&Memory(b"PNG and more bytes".to_vec()))),
            Err("no TIFF".to_owned())
        );
        assert!(now(read(&Memory(small()[..40].to_vec()))).is_err());
    }

    /// A little-endian `BigTIFF` of one directory at byte 16: its count of fields, then `after`
    fn big(count: u64, after: &[u8]) -> Memory {
        let mut file = b"II\x2b\0\x08\0\0\0".to_vec();

        file.extend_from_slice(&16u64.to_le_bytes());
        file.extend_from_slice(&count.to_le_bytes());
        file.extend_from_slice(after);
        file.resize(256, 0);

        Memory(file)
    }

    /// A field of a `BigTIFF`: 64-bit numbers (type 16)
    fn big_field(count: u64, value: u64) -> Vec<u8> {
        [
            324u16.to_le_bytes().as_slice(),
            &16u16.to_le_bytes(),
            &count.to_le_bytes(),
            &value.to_le_bytes(),
        ]
        .concat()
    }

    #[test]
    fn counts_and_offsets_that_overflow_are_errors() {
        // 0x0CCC…CD fields of 20 bytes are 4 bytes once wrapped, 2^61 numbers of 8 bytes none
        assert!(now(read(&big(0x0ccc_cccc_cccc_cccd, &[]))).is_err());
        assert!(now(read(&big(1, &big_field(1 << 61, 0)))).is_err());
        assert!(now(read(&big(1, &big_field(4, u64::MAX - 8)))).is_err());

        let mut far = big(0, &[]);

        far.0[8..16].copy_from_slice(&(u64::MAX - 3).to_le_bytes());
        assert!(now(read(&far)).is_err());
        // The same head with a field that is there
        assert!(now(read(&big(1, &big_field(1, 7)))).is_ok());
    }

    #[test]
    fn a_field_of_no_use_is_not_asked_for() {
        // Past the end of the file: an error if it was asked for
        let mut field = big_field(4, 1000);

        assert!(now(read(&big(1, &field))).is_err());
        field[..2].copy_from_slice(&65000u16.to_le_bytes());
        assert!(now(read(&big(1, &field))).is_ok());
    }

    #[test]
    fn a_field_larger_than_any_tile_index_is_not_asked_for() {
        /// A file that is never read for more than the fields may take
        struct Counted(Memory);

        impl ReadBytes for Counted {
            async fn read_bytes(&self, offset: u64, length: u64) -> Result<Vec<u8>, String> {
                assert!(length <= FIELD_BYTES, "{length} bytes asked for");
                self.0.read_bytes(offset, length).await
            }
        }

        assert!(now(read(&Counted(big(1, &big_field(1 << 30, 64))))).is_err());
        assert!(now(read(&Counted(big(1 << 40, &[])))).is_err());
    }

    #[test]
    fn a_tile_is_decompressed_up_to_its_pixels() {
        use std::io::Write;

        let data: Vec<u8> = (0..200_000u32).map(|i| (i % 7) as u8).collect();
        let mut deflate = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());

        deflate.write_all(&data).expect("written in memory");

        let deflate = deflate.finish().expect("written in memory");
        let lzw = weezl::encode::Encoder::with_tiff_size_switch(weezl::BitOrder::Msb, 8)
            .encode(&data)
            .expect("bytes");

        for (compression, tile) in [(compression::DEFLATE, &deflate), (compression::LZW, &lzw)] {
            let read = |width: usize, height: usize| {
                decoding(compression, 1, 8, SampleFormat::Unsigned, true).samples(tile, width, height)
            };

            assert_eq!(read(400, 500), Ok(Samples::U8(data.clone())));
            assert_eq!(read(4, 4), Ok(Samples::U8(data[..16].to_vec())));
            // Longer than the stream: zero past it
            let Ok(Samples::U8(longer)) = read(400, 501) else {
                panic!("a tile of bytes");
            };

            assert_eq!((&longer[..200_000], &longer[200_000..]), (&data[..], &[0; 400][..]));
            assert!(read(u32::MAX as usize, u32::MAX as usize).is_err());
            assert!(read(1 << 20, 1 << 20).is_err());
        }
    }

    #[test]
    fn horizontal_differencing_wraps_and_big_endian_bytes_are_swapped() {
        // Two rows of two 16-bit samples, big-endian: 1, +2 then 65535, +2 (wraps to 1)
        let tile = [0, 1, 0, 2, 255, 255, 0, 2];
        let samples = decoding(compression::NONE, 2, 16, SampleFormat::Unsigned, false)
            .samples(&tile, 2, 2)
            .expect("samples");

        assert_eq!(samples, Samples::U16(vec![1, 3, 65535, 1]));
    }

    #[test]
    fn horizontal_differencing_of_floats_sums_their_bits() {
        // As libtiff's `horDiff32` and `horDiff64` write them: the bits of each value less the one before, as integers
        let values = [120.5f32, 121.25, -3.0];
        let bits = values.map(f32::to_bits);
        let tile = [bits[0], bits[1].wrapping_sub(bits[0]), bits[2].wrapping_sub(bits[1])].map(u32::to_le_bytes);
        let samples = decoding(compression::NONE, 2, 32, SampleFormat::Float, true)
            .samples(tile.as_flattened(), 3, 1)
            .expect("samples");

        assert_eq!(samples, Samples::F32(values.to_vec()));

        let bits = [1.5f64, -2.25].map(f64::to_bits);
        let tile = [bits[0], bits[1].wrapping_sub(bits[0])].map(u64::to_be_bytes);
        let samples = decoding(compression::NONE, 2, 64, SampleFormat::Float, false)
            .samples(tile.as_flattened(), 2, 1)
            .expect("samples");

        assert_eq!(samples, Samples::F64(vec![1.5, -2.25]));
    }

    /// A directory of fields of numbers
    fn fields(fields: &[(u16, &[f64])]) -> Directory {
        Directory {
            fields: fields
                .iter()
                .map(|&(tag, numbers)| (tag, Field::Numbers(numbers.to_vec())))
                .collect(),
        }
    }

    #[test]
    fn numbers_of_a_size_not_read_are_refused() {
        // Unsigned 1, signed 2, floating point 3
        let read = |bits: f64, format: f64| fields(&[(258, &[bits]), (339, &[format])]).decoding(true).is_ok();

        assert!(read(8.0, 1.0) && read(32.0, 2.0) && read(32.0, 3.0) && read(64.0, 3.0));
        assert!(!read(16.0, 3.0) && !read(64.0, 1.0) && !read(64.0, 2.0));
        // Complex integers, as a radar's image holds them
        assert!(read(32.0, 4.0) && !read(32.0, 5.0));
    }

    #[test]
    fn a_palette_gives_its_colors_and_the_colors_not_read_are_refused() {
        // Photometric interpretation 3 with the color map of tag 320: reds, greens, then blues, of 16 bits
        let mut map = vec![0.0; 768];

        (map[5], map[256 + 5], map[512 + 5]) = (65535.0, 32768.0, 256.0);

        let read = |photometric: f64, compression: f64, map: &[f64]| {
            fields(&[(259, &[compression]), (262, &[photometric]), (320, map)]).decoding(true)
        };
        let palette = read(3.0, 1.0, &map).expect("a palette").palette.expect("its colors");

        assert_eq!((palette.len(), palette[5], palette[6]), (256, [255, 128, 1], [0; 3]));
        // Channels of 8 bits
        (map[5], map[256 + 5], map[512 + 5]) = (255.0, 128.0, 1.0);
        assert_eq!(
            read(3.0, 1.0, &map).expect("a palette").palette.expect("its colors")[5],
            [255, 128, 1]
        );
        assert!(read(3.0, 1.0, &map[..700]).is_err());
        // CMYK and YCbCr as samples; a JPEG image says its own colors
        assert!(read(5.0, 1.0, &[]).is_err() && read(6.0, 8.0, &[]).is_err());
        assert!(read(6.0, 7.0, &[]).is_ok() && read(0.0, 1.0, &[]).is_ok());
    }

    #[test]
    fn the_alpha_is_the_extra_sample_said_to_be_one() {
        let alpha = |samples: f64, extra: &[f64]| {
            fields(&[(277, &[samples]), (338, extra)])
                .decoding(true)
                .expect("read")
                .alpha
        };

        // ExtraSamples: 0 unspecified (a near infrared band), 1 associated alpha, 2 unassociated
        assert_eq!(alpha(4.0, &[2.0]), Some(3));
        assert_eq!(alpha(2.0, &[1.0]), Some(1));
        assert_eq!(alpha(5.0, &[0.0, 2.0]), Some(4));
        assert_eq!(alpha(4.0, &[0.0]), None);
        assert_eq!(alpha(4.0, &[]), None);
    }

    #[test]
    fn the_floating_point_predictor_gathers_each_value_from_its_planes() {
        let values = [1.5f32, -2.25, 1000.0];
        // The planes of the big-endian bytes, most significant first, then differenced along the row
        let mut planes: Vec<u8> = (0..4)
            .flat_map(|b| values.iter().map(move |v| v.to_be_bytes()[b]))
            .collect();

        for k in (1..planes.len()).rev() {
            planes[k] = planes[k].wrapping_sub(planes[k - 1]);
        }

        let samples = decoding(compression::NONE, 3, 32, SampleFormat::Float, true)
            .samples(&planes, 3, 1)
            .expect("samples");

        assert_eq!(samples, Samples::F32(values.to_vec()));
    }

    #[test]
    fn the_floating_point_predictor_sums_the_bytes_of_the_same_band() {
        // Two pixels of two bands. libtiff's `fpDiff`: the planes of the row's bytes, each less the byte two before
        let values = [1.5f32, 900.0, 2.5, -7.0];
        let mut planes: Vec<u8> = (0..4)
            .flat_map(|b| values.iter().map(move |v| v.to_be_bytes()[b]))
            .collect();

        for k in (2..planes.len()).rev() {
            planes[k] = planes[k].wrapping_sub(planes[k - 2]);
        }

        let two_bands = Decoding {
            samples: 2,
            ..decoding(compression::NONE, 3, 32, SampleFormat::Float, true)
        };

        assert_eq!(two_bands.samples(&planes, 2, 1), Ok(Samples::F32(values.to_vec())));
    }

    #[test]
    fn a_jpeg_tile_takes_its_file_s_tables() {
        let jpeg = Decoding {
            jpeg_tables: Some(vec![0xff, 0xd8, 1, 2, 0xff, 0xd9]),
            ..decoding(compression::JPEG, 1, 8, SampleFormat::Unsigned, true)
        };

        assert_eq!(
            jpeg.encoded_image(&[0xff, 0xd8, 9, 0xff, 0xd9]),
            Some(vec![0xff, 0xd8, 1, 2, 9, 0xff, 0xd9])
        );
        assert!(jpeg.samples(&[0; 4], 1, 1).is_err());
    }
}
