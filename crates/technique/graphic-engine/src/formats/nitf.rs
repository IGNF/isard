//! NITF 2.1 (MIL-STD-2500C, STANAG 4545): the images of a file, their blocks decoded into pixels, and their corners.
//! Its header (its image segments' lengths), each image subheader (size, blocks, bands and their look-up tables,
//! compression, `IGEOLO` corners), then the blocks:
//!
//! - uncompressed (`NC`, `NM`): 8-bit samples, one band (grey, or colors through its look-up tables) or three (RGB),
//!   interleaved by pixel (`P`), by block (`B`), by row (`R`) or band after band (`S`);
//! - JPEG (`C3`, `M3`): each block a JPEG image of its own;
//! - vector quantization (`C4`, `M4`): the frames of CADRG maps and CIB images (MIL-PRF-89038, 89041), RPF's sections
//!   found through the `RPFHDR` extension: 6 × 6 subframes of 256 × 256 pixels, each 64 × 64 codes of 12 bits, a code a
//!   4 × 4 kernel of the four compression tables, its values colors of the band's look-up tables. The frame's corners
//!   from its coverage section.
//!
//! Masked images (`NM`, `M3`, `M4`) leave out their blocks marked missing. Read from a whole file's bytes; what the
//! corners mean on a map is the domain's (`isard_layers::xyz::nitf`).

use std::fmt;
use std::ops::Range;
use zune_jpeg::JpegDecoder;
use zune_jpeg::zune_core::bytestream::ZCursor;
use zune_jpeg::zune_core::colorspace::ColorSpace;
use zune_jpeg::zune_core::options::DecoderOptions;

/// Why a file's images are not read
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The bytes do not start as a NITF file's
    NotNitf,
    /// A header or a section ends past the bytes
    Truncated,
    /// An image of a compression not read (JPEG 2000, `C8`), its code
    Compression(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotNitf => f.write_str("not a NITF file"),
            Self::Truncated => f.write_str("a NITF file cut short"),
            Self::Compression(code) => write!(f, "a NITF image of compression {code} is not read (NC, C3, C4)"),
        }
    }
}

/// A corner of an image: longitude and latitude, degrees
pub type Corner = [f64; 2];

/// What a file holds: its images
#[derive(Clone, Debug, PartialEq)]
pub struct File {
    /// Its version, as its header writes it (`02.10`)
    pub version: String,
    /// Its images, in the file's order; one of a compression not read as `Error::Compression`, the others read all the
    /// same
    pub images: Vec<Result<Image, Error>>,
}

/// An image of the file: what its subheader says, and where its blocks are
#[derive(Clone, Debug, PartialEq)]
pub struct Image {
    /// Pixels down
    pub rows: usize,
    /// Pixels across
    pub columns: usize,
    /// Blocks across
    pub blocks_per_row: usize,
    /// Blocks down
    pub blocks_per_column: usize,
    /// Pixels a block across
    pub block_width: usize,
    /// Pixels a block down
    pub block_height: usize,
    /// Its bands
    pub bands: usize,
    /// Bits a pixel's sample
    pub bits_per_pixel: usize,
    /// `MONO`, `RGB`, `RGB/LUT`…
    pub representation: String,
    /// `NC`, `NM`, `C3`, `M3`, `C4`, `M4`…
    pub compression: String,
    /// How the bands of a block are laid: `B`, `P`, `R` or `S`
    pub mode: String,
    /// Its corners: top left, top right, bottom right, bottom left; none where the file does not give them in
    /// longitudes and latitudes
    pub corners: Option<[Corner; 4]>,
    /// Whether `corners` are the centers of the corner pixels (`IGEOLO`), rather than the image's outer corners (a
    /// CADRG or CIB frame's coverage section)
    pub corners_at_pixel_centers: bool,
    /// The first band's look-up tables, where they are in the file (red, green, blue; grey alone for one)
    pub luts: Vec<Range<usize>>,
    /// Where each block's data starts in the file, none for a block missing
    pub block_offsets: Vec<Option<usize>>,
    /// Where the image's data ends in the file
    pub data_end: usize,
    /// A CADRG or CIB frame's four compression tables, where they are in the file: a code's 4 × 4 kernel, its row `t`
    /// in table `t`, 4 bytes a code
    pub rpf_tables: Option<[Range<usize>; 4]>,
}

/// Codes a subframe of a CADRG or CIB frame across and down, each a 4 × 4 kernel of pixels
const RPF_CODES: usize = 64;
/// Bytes of a subframe: its codes of 12 bits
const RPF_SUBFRAME_BYTES: usize = RPF_CODES * RPF_CODES * 3 / 2;
/// RPF's sections, by their identifier in the location section
const RPF_COVERAGE: usize = 130;
const RPF_LOOKUP: usize = 132;
const RPF_IMAGE_DESCRIPTION: usize = 136;
const RPF_SPATIAL_DATA: usize = 140;
/// An offset that marks a block missing, in a mask table
const MISSING: usize = 0xffff_ffff;

/// The bytes of a field: `length` from `at`
fn field(bytes: &[u8], at: usize, length: usize) -> Result<&[u8], Error> {
    at.checked_add(length)
        .and_then(|end| bytes.get(at..end))
        .ok_or(Error::Truncated)
}

/// A field's text, without the spaces around it; empty where it is not text
fn text(bytes: &[u8], at: usize, length: usize) -> Result<&str, Error> {
    Ok(std::str::from_utf8(field(bytes, at, length)?).unwrap_or("").trim())
}

/// A field's number, written in digits; 0 where it is not one
fn number(bytes: &[u8], at: usize, length: usize) -> Result<usize, Error> {
    Ok(text(bytes, at, length)?.parse().unwrap_or(0))
}

/// RPF's and the mask tables' numbers: big-endian
fn u16_at(bytes: &[u8], at: usize) -> Result<usize, Error> {
    let b = field(bytes, at, 2)?;

    Ok(usize::from(u16::from_be_bytes([b[0], b[1]])))
}

fn u32_at(bytes: &[u8], at: usize) -> Result<usize, Error> {
    let b = field(bytes, at, 4)?;

    Ok(u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize)
}

fn f64_at(bytes: &[u8], at: usize) -> Result<f64, Error> {
    let b = field(bytes, at, 8)?;

    Ok(f64::from_be_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]))
}

/// A reader of fields moving along a header
struct Fields<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Fields<'a> {
    fn text(&mut self, length: usize) -> Result<&'a str, Error> {
        let value = text(self.bytes, self.at, length)?;

        self.at += length;

        Ok(value)
    }

    fn number(&mut self, length: usize) -> Result<usize, Error> {
        let value = number(self.bytes, self.at, length)?;

        self.at += length;

        Ok(value)
    }

    fn skip(&mut self, length: usize) {
        self.at += length;
    }

    /// The descriptions of an image's `bands` read past, the first band's look-up tables kept: where each is in the
    /// file
    fn first_band_luts(&mut self, bands: usize) -> Result<Vec<Range<usize>>, Error> {
        let mut luts = Vec::new();

        for band in 0..bands {
            self.skip(2 + 6 + 1 + 3);

            let count = self.number(1)?;
            let entries = if count > 0 { self.number(5)? } else { 0 };

            for _ in 0..count {
                if band == 0 {
                    luts.push(self.at..self.at + entries);
                }
                self.skip(entries);
            }
        }

        Ok(luts)
    }
}

/// Degrees of an `IGEOLO` corner: `ddmmssXdddmmssY` (`ICORDS` `G`), or `±dd.ddd±ddd.ddd` (`D`)
fn corner(text: &str, decimal: bool) -> Corner {
    let part =
        |range: Range<usize>| -> f64 { text.get(range).and_then(|part| part.trim().parse().ok()).unwrap_or(0.0) };

    if decimal {
        return [part(7..15), part(0..7)];
    }

    let degrees = |d: Range<usize>, m: Range<usize>, s: Range<usize>, hemisphere: usize| {
        let sign = match text.as_bytes().get(hemisphere) {
            Some(b'S' | b'W') => -1.0,
            _ => 1.0,
        };

        sign * (part(d) + part(m) / 60.0 + part(s) / 3600.0)
    };

    [degrees(7..10, 10..12, 12..14, 14), degrees(0..2, 2..4, 4..6, 6)]
}

/// What a CADRG or CIB frame's sections give: its corners, its compression tables, where its subframes are
struct RpfFrame {
    corners: [Corner; 4],
    tables: [Range<usize>; 4],
    offsets: Vec<Option<usize>>,
}

/// A CADRG or CIB frame's sections, from its location section at `location` in the file: its corners from its
/// coverage section, its compression tables, its `subframes`' places (none for those missing); none without one of
/// its sections
fn rpf_frame(bytes: &[u8], location: usize, subframes: usize) -> Result<Option<RpfFrame>, Error> {
    let table_offset = u32_at(bytes, location + 2)?;
    let records = u16_at(bytes, location + 6)?;
    let record_length = u16_at(bytes, location + 8)?;
    let mut sections = [None; 4];

    for i in 0..records {
        let at = location + table_offset + i * record_length;
        let id = u16_at(bytes, at)?;
        let wanted = [RPF_COVERAGE, RPF_LOOKUP, RPF_IMAGE_DESCRIPTION, RPF_SPATIAL_DATA];

        if let Some(which) = wanted.iter().position(|&section| section == id) {
            sections[which] = Some(u32_at(bytes, at + 6)?);
        }
    }

    let [Some(coverage), Some(lookup), Some(description), Some(spatial)] = sections else {
        return Ok(None);
    };
    // Latitude then longitude of the north-west, south-west, north-east and south-east corners
    let mut c = [0.0; 8];

    for (i, value) in c.iter_mut().enumerate() {
        *value = f64_at(bytes, coverage + 8 * i)?;
    }

    let tables_at = lookup + u32_at(bytes, lookup)?;
    let table_record = u16_at(bytes, lookup + 4)?;
    let mut tables = [0..0, 0..0, 0..0, 0..0];

    for (t, table) in tables.iter_mut().enumerate() {
        let at = tables_at + t * table_record;
        let codes = u32_at(bytes, at + 2)?;
        let values = u16_at(bytes, at + 6)?;
        let start = lookup + u32_at(bytes, at + 10)?;

        *table = start..start + codes * values;
    }

    let mask_at = u32_at(bytes, description + 20)?;
    let mut offsets = Vec::with_capacity(subframes);

    for i in 0..subframes {
        if mask_at == MISSING {
            offsets.push(Some(spatial + i * RPF_SUBFRAME_BYTES));
            continue;
        }

        // The mask: its record lengths (subframes, transparency), the transparent code's bits and the code, then the
        // subframes' offsets
        let mask = description + mask_at;
        let sequence = u16_at(bytes, mask)?;
        let code_bits = u16_at(bytes, mask + 4)?;
        let first = mask + 6 + code_bits.div_ceil(8);
        let offset = if sequence > 0 {
            u32_at(bytes, first + 4 * i)?
        } else {
            i * RPF_SUBFRAME_BYTES
        };

        offsets.push((offset != MISSING).then_some(spatial + offset));
    }

    Ok(Some(RpfFrame {
        corners: [[c[1], c[0]], [c[5], c[4]], [c[7], c[6]], [c[3], c[2]]],
        tables,
        offsets,
    }))
}

/// A masked image's block offsets, from the mask table its data starts with (at `data_at`); none when the table
/// lists no block
fn masked_offsets(bytes: &[u8], data_at: usize, blocks: usize) -> Result<Option<Vec<Option<usize>>>, Error> {
    let image_data_offset = u32_at(bytes, data_at)?;
    let block_record_length = u16_at(bytes, data_at + 4)?;
    let pad_pixel_bits = u16_at(bytes, data_at + 8)?;

    if block_record_length == 0 {
        return Ok(None);
    }

    let first = data_at + 10 + pad_pixel_bits.div_ceil(8);
    let mut offsets = Vec::with_capacity(blocks);

    for i in 0..blocks {
        let offset = u32_at(bytes, first + 4 * i)?;

        offsets.push((offset != MISSING).then_some(data_at + image_data_offset + offset));
    }

    Ok(Some(offsets))
}

/// Where each JPEG image of an unmasked image's data starts: one after the other, each from its start of image
/// (`FFD8`) to its end (`FFD9`)
fn jpeg_offsets(bytes: &[u8], data: Range<usize>, blocks: usize) -> Vec<Option<usize>> {
    let marker = |at: usize, second: u8| bytes.get(at) == Some(&0xff) && bytes.get(at + 1) == Some(&second);
    let mut offsets = Vec::with_capacity(blocks);
    let mut at = data.start;

    while at + 1 < data.end && offsets.len() < blocks {
        if marker(at, 0xd8) {
            offsets.push(Some(at));
            while at + 1 < data.end && !marker(at, 0xd9) {
                at += 1;
            }
        }
        at += 1;
    }

    offsets
}

/// An image subheader at `at`, its data in `data`; `rpf_location`: the file's RPF location section, if it has one
fn image(bytes: &[u8], at: usize, data: Range<usize>, rpf_location: Option<usize>) -> Result<Image, Error> {
    let mut h = Fields { bytes, at: at + 333 };
    let rows = h.number(8)?;
    let columns = h.number(8)?;

    h.skip(3);

    let representation = h.text(8)?.to_owned();

    h.skip(8 + 2 + 1);

    let coordinates = h.text(1)?;
    let mut corners = None;

    if !coordinates.is_empty() {
        if coordinates == "G" || coordinates == "D" {
            let texts = std::str::from_utf8(field(bytes, h.at, 60)?).unwrap_or("");
            let at_index = |i: usize| corner(texts.get(15 * i..15 * i + 15).unwrap_or(""), coordinates == "D");

            corners = Some([at_index(0), at_index(1), at_index(2), at_index(3)]);
        }
        h.skip(60);
    }

    let comments = h.number(1)?;

    h.skip(80 * comments);

    let compression = h.text(2)?.to_owned();

    if compression != "NC" && compression != "NM" {
        h.skip(4);
    }

    let mut bands = h.number(1)?;

    if bands == 0 {
        bands = h.number(5)?;
    }

    let luts = h.first_band_luts(bands)?;

    h.skip(1);

    if !["NC", "NM", "C3", "M3", "C4", "M4"].contains(&compression.as_str()) {
        return Err(Error::Compression(compression));
    }

    let mode = h.text(1)?.to_owned();
    let blocks_per_row = h.number(4)?;
    let blocks_per_column = h.number(4)?;
    let block_width = match h.number(4)? {
        0 => columns,
        width => width,
    };
    let block_height = match h.number(4)? {
        0 => rows,
        height => height,
    };
    let bits_per_pixel = h.number(2)?;
    let blocks = blocks_per_row * blocks_per_column;
    let masked = compression.starts_with('M') || compression == "NM";
    let mut image = Image {
        rows,
        columns,
        blocks_per_row,
        blocks_per_column,
        block_width,
        block_height,
        bands,
        bits_per_pixel,
        representation,
        mode,
        corners,
        corners_at_pixel_centers: true,
        luts,
        block_offsets: Vec::new(),
        data_end: data.end,
        rpf_tables: None,
        compression,
    };

    match image.compression.as_str() {
        "C4" | "M4" => {
            if let Some(location) = rpf_location
                && let Some(frame) = rpf_frame(bytes, location, blocks)?
            {
                image.corners = Some(frame.corners);
                image.corners_at_pixel_centers = false;
                image.rpf_tables = Some(frame.tables);
                image.block_offsets = frame.offsets;
            }
        }
        "C3" | "M3" => {
            let listed = if masked {
                masked_offsets(bytes, data.start, blocks)?
            } else {
                None
            };

            image.block_offsets = listed.unwrap_or_else(|| jpeg_offsets(bytes, data, blocks));
        }
        _ => {
            let listed = if masked {
                masked_offsets(bytes, data.start, blocks)?
            } else {
                None
            };
            // Band after band (`S`): a block here is one band's, the other bands' after every block of the first
            let block_bytes = block_width * block_height * if image.mode == "S" { 1 } else { bands };

            image.block_offsets =
                listed.unwrap_or_else(|| (0..blocks).map(|i| Some(data.start + i * block_bytes)).collect());
        }
    }

    Ok(image)
}

impl File {
    /// A NITF 2.1 file's images, read from its whole bytes
    ///
    /// # Errors
    ///
    /// The bytes are not a NITF file's, or end before what its headers announce
    pub fn parse(bytes: &[u8]) -> Result<Self, Error> {
        if bytes.get(..4) != Some(b"NITF") {
            return Err(Error::NotNitf);
        }

        let version = text(bytes, 4, 5)?.to_owned();
        let header_length = number(bytes, 354, 6)?;
        let count = number(bytes, 360, 3)?;
        // The file header's extensions, after the other segments' lengths: `RPFHDR`, where a CADRG or CIB frame keeps
        // its location section
        let mut h = Fields {
            bytes,
            at: 363 + 16 * count,
        };

        // Graphics (10 bytes of lengths each), reserved, texts (9), data extensions (13), reserved extensions (11)
        for lengths in [10, 0, 9, 13, 11] {
            let segments = h.number(3)?;

            h.skip(lengths * segments);
        }

        let user_length = h.number(5)?;

        h.skip(user_length);

        let extended_length = h.number(5)?;
        let rpf_location = if extended_length > 3 {
            rpf_header(bytes, h.at + 3, extended_length - 3)?
        } else {
            None
        };
        let mut at = header_length;
        let mut images = Vec::with_capacity(count);

        for i in 0..count {
            let subheader = number(bytes, 363 + 16 * i, 6)?;
            let data = number(bytes, 369 + 16 * i, 10)?;
            let data_at = at + subheader;

            images.push(match image(bytes, at, data_at..data_at + data, rpf_location) {
                Err(error @ (Error::NotNitf | Error::Truncated)) => return Err(error),
                read => read,
            });
            at = data_at + data;
        }

        Ok(Self { version, images })
    }
}

/// Where a frame's location section is, from the `RPFHDR` extension of the header's extensions (`length` bytes from
/// `at`: each a tag of 6 bytes, its length in 5, its data); none without it
fn rpf_header(bytes: &[u8], at: usize, length: usize) -> Result<Option<usize>, Error> {
    let mut p = at;

    while p + 11 <= at + length {
        let size = number(bytes, p + 6, 5)?;

        if text(bytes, p, 6)? == "RPFHDR" {
            return u32_at(bytes, p + 11 + 44).map(Some);
        }
        p += 11 + size;
    }

    Ok(None)
}

/// The colors of a band's values: through its look-up tables (red, green and blue, or one for the three), grey
/// without them
struct Palette<'a> {
    tables: Option<[&'a [u8]; 3]>,
}

impl<'a> Palette<'a> {
    fn new(bytes: &'a [u8], image: &Image) -> Self {
        let table = |i: usize| image.luts.get(i).and_then(|range| bytes.get(range.clone()));
        let tables = match image.luts.len() {
            0 => None,
            1 | 2 => table(0).map(|grey| [grey; 3]),
            _ => table(0).zip(table(1)).zip(table(2)).map(|((r, g), b)| [r, g, b]),
        };

        Self { tables }
    }

    fn color(&self, value: u8) -> [u8; 4] {
        let Some([r, g, b]) = self.tables else {
            return [value, value, value, 255];
        };
        let at = |table: &[u8]| table.get(usize::from(value)).copied().unwrap_or(0);

        [at(r), at(g), at(b), 255]
    }
}

impl Image {
    /// Block `index`'s pixels (rows of blocks from the top, each from the left) as RGBA, `block_width` ×
    /// `block_height`; none where the block is missing, or is not read (cut short, samples of another size than 8
    /// bits, a JPEG image that does not decode)
    #[must_use]
    pub fn block_pixels(&self, bytes: &[u8], index: usize) -> Option<Vec<u8>> {
        let offset = (*self.block_offsets.get(index)?)?;

        match self.compression.as_str() {
            "C3" | "M3" => self.jpeg_pixels(bytes, offset),
            "C4" | "M4" => self.rpf_pixels(bytes, offset),
            _ => self.plain_pixels(bytes, offset),
        }
    }

    /// An uncompressed block's pixels
    fn plain_pixels(&self, bytes: &[u8], offset: usize) -> Option<Vec<u8>> {
        if self.bits_per_pixel != 8 {
            return None;
        }

        let (width, pixels) = (self.block_width, self.block_width * self.block_height);
        let blocks = self.blocks_per_row * self.blocks_per_column;
        let palette = Palette::new(bytes, self);
        let mut out = Vec::with_capacity(pixels * 4);

        if self.bands < 3 {
            let values = bytes.get(offset..offset + pixels)?;

            for &value in values {
                out.extend_from_slice(&palette.color(value));
            }

            return Some(out);
        }

        // Where band `b` of pixel `p` is, from the block's start
        let sample_at = |p: usize, b: usize| match self.mode.as_str() {
            "P" => p * self.bands + b,
            "R" => (p / width) * width * self.bands + b * width + p % width,
            "S" => b * blocks * pixels + p,
            _ => b * pixels + p,
        };
        let block = bytes.get(offset..)?;

        for p in 0..pixels {
            let sample = |b: usize| block.get(sample_at(p, b)).copied();

            out.extend_from_slice(&[sample(0)?, sample(1)?, sample(2)?, 255]);
        }

        Some(out)
    }

    /// A subframe's pixels of a CADRG or CIB frame: each code of 12 bits a 4 × 4 kernel, its row `t` in table `t`
    fn rpf_pixels(&self, bytes: &[u8], offset: usize) -> Option<Vec<u8>> {
        let tables = self.rpf_tables.as_ref()?;
        let codes = bytes.get(offset..offset + RPF_SUBFRAME_BYTES)?;
        let kernels = [
            bytes.get(tables[0].clone())?,
            bytes.get(tables[1].clone())?,
            bytes.get(tables[2].clone())?,
            bytes.get(tables[3].clone())?,
        ];
        let palette = Palette::new(bytes, self);
        let width = RPF_CODES * 4;
        let mut out = vec![0; width * width * 4];

        for row in 0..RPF_CODES {
            for k in 0..RPF_CODES {
                // Two codes in three bytes
                let at = row * (RPF_CODES * 3 / 2) + (k / 2) * 3;
                let (b0, b1, b2) = (
                    usize::from(codes[at]),
                    usize::from(codes[at + 1]),
                    usize::from(codes[at + 2]),
                );
                let code = if k % 2 == 0 {
                    (b0 << 4) | (b1 >> 4)
                } else {
                    ((b1 & 0x0f) << 8) | b2
                };

                for (t, kernel) in kernels.iter().enumerate() {
                    for c in 0..4 {
                        let value = kernel.get(code * 4 + c).copied().unwrap_or(0);
                        let pixel = (row * 4 + t) * width + k * 4 + c;

                        out[4 * pixel..4 * pixel + 4].copy_from_slice(&palette.color(value));
                    }
                }
            }
        }

        Some(out)
    }

    /// A JPEG block's pixels: its image decoded, laid at the block's top left where it has another size
    fn jpeg_pixels(&self, bytes: &[u8], offset: usize) -> Option<Vec<u8>> {
        let options = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGBA);
        let mut decoder = JpegDecoder::new_with_options(ZCursor::new(bytes.get(offset..self.data_end)?), options);
        let pixels = decoder.decode().ok()?;
        let info = decoder.info()?;
        let (width, height) = (usize::from(info.width), usize::from(info.height));

        if (width, height) == (self.block_width, self.block_height) {
            return Some(pixels);
        }

        let mut out = vec![0; self.block_width * self.block_height * 4];
        let across = width.min(self.block_width) * 4;

        for row in 0..height.min(self.block_height) {
            let from = pixels.get(row * width * 4..row * width * 4 + across)?;

            out[row * self.block_width * 4..row * self.block_width * 4 + across].copy_from_slice(from);
        }

        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::corner;

    #[test]
    fn corners_are_read_in_degrees_minutes_seconds_and_in_decimal_degrees() {
        let [lon, lat] = corner("445500N0063630E", false);

        assert!((lon - (6.0 + 36.0 / 60.0 + 30.0 / 3600.0)).abs() < 1e-12);
        assert!((lat - (44.0 + 55.0 / 60.0)).abs() < 1e-12);
        assert_eq!(corner("123456S1234567W", false)[0].signum(), -1.0);
        assert_eq!(corner("-44.934+006.592", true), [6.592, -44.934]);
    }
}
