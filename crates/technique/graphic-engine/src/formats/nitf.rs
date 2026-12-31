//! NITF 2.1 (MIL-STD-2500C), NSIF 1.0 (STANAG 4545, the same format under its own name) and NITF 2.0 (MIL-STD-2500A,
//! the older CADRG and CIB products; its fields where GDAL's `nitflib` reads them, `frmts/nitf/nitffile.cpp` and
//! `nitfimage.c` of GDAL 3.12, a file of that version read as GDAL does by `tests/nitf.rs`): the images of a file,
//! their blocks decoded into pixels, and their corners. Its header (its image segments' lengths), each image subheader
//! (size, blocks, bands and their look-up tables, compression, `IGEOLO` corners), then the blocks:
//!
//! - uncompressed (`NC`, `NM`): 8-bit samples, one band (grey, or colors through its look-up tables) or three (RGB),
//!   interleaved by pixel (`P`), by block (`B`), by row (`R`) or band after band (`S`);
//! - JPEG (`C3`, `M3`): each block a JPEG image of its own;
//! - vector quantization (`C4`, `M4`): the frames of CADRG maps and CIB images (MIL-PRF-89038, 89041), RPF's sections
//!   found through the `RPFHDR` extension: 6 × 6 subframes of 256 × 256 pixels, each 64 × 64 codes of 12 bits, a code a
//!   4 × 4 kernel of the four compression tables, its values colors of the band's look-up tables. The frame's corners
//!   from its coverage section.
//!
//! The sizes a file announces are checked against its bytes before anything is allocated for them. Masked images
//! (`NM`, `M3`, `M4`) leave out their blocks marked missing. Read from a whole file's bytes; what the
//! corners mean on a map is the domain's (`isard_layers::xyz::nitf`).

use isard_data::bounds;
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
    /// A version of the format not read, as the file writes it (`01.10`)
    Version(String),
    /// An image of a compression not read (JPEG 2000, `C8`), its code
    Compression(String),
    /// An uncompressed image of pixels not read, their bits (11 or 16, a panchromatic sensor's)
    BitsPerPixel(usize),
    /// An image of vector quantization without the RPF sections that hold its compression tables
    NoRpfSections,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotNitf => f.write_str("not a NITF file"),
            Self::Truncated => f.write_str("a NITF file cut short"),
            Self::Version(version) => write!(f, "NITF {version} is not read (2.0, 2.1, NSIF 1.0)"),
            Self::BitsPerPixel(bits) => write!(f, "a NITF image of {bits} bits a pixel is not read (8)"),
            Self::NoRpfSections => {
                f.write_str("a NITF image of vector quantization without its RPF sections (not a CADRG or CIB frame)")
            }
            Self::Compression(code) => write!(f, "a NITF image of compression {code} is not read (NC, C3, C4)"),
        }
    }
}

/// A corner of an image: longitude and latitude, degrees
pub type Corner = [f64; 2];

/// What a file holds: its images
#[derive(Clone, Debug, PartialEq)]
pub struct File {
    /// Its version, as its header writes it (`02.10`, `02.00`, `01.00` for NSIF)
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
    /// Where each block's data starts in the file, none for a block missing. For bands laid one after the other (`S`),
    /// every block of the first, then of the second, then of the third: the bands past it are not drawn
    pub block_offsets: Vec<Option<usize>>,
    /// Where the image's data ends in the file: at the file's end for one cut short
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
/// What a NITF 2.0 header writes for a downgrade that depends on an event, whose description of 40 characters follows
const DOWNGRADED_BY_EVENT: &[u8] = b"999998";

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

/// What the mask table a masked image's data starts with says
struct Mask {
    /// Where the blocks' data starts in the file, after the table
    data_at: usize,
    /// Where each block starts, none for those missing; None when the table lists no block
    offsets: Option<Vec<Option<usize>>>,
}

/// The mask table at `table_at`, the first `blocks` of those it lists
fn mask(bytes: &[u8], table_at: usize, blocks: usize) -> Result<Mask, Error> {
    let data_at = table_at + u32_at(bytes, table_at)?;
    let block_record_length = u16_at(bytes, table_at + 4)?;
    let pad_pixel_bits = u16_at(bytes, table_at + 8)?;

    if block_record_length == 0 {
        return Ok(Mask { data_at, offsets: None });
    }

    let first = table_at + 10 + pad_pixel_bits.div_ceil(8);
    let offsets = (0..blocks)
        .map(|i| {
            let offset = u32_at(bytes, first + 4 * i)?;

            Ok((offset != MISSING).then_some(data_at + offset))
        })
        .collect::<Result<_, Error>>()?;

    Ok(Mask {
        data_at,
        offsets: Some(offsets),
    })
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

/// What the images of a file are read with
struct Reading<'a> {
    bytes: &'a [u8],
    /// NITF 2.0's fields, rather than 2.1's
    older: bool,
    /// The file's RPF location section, if it has one
    rpf_location: Option<usize>,
    /// The blocks its images may still list: each takes a byte of the file at least
    blocks_left: usize,
}

/// An image subheader at `at`, its data in `data`
#[expect(clippy::too_many_lines, reason = "the subheader's fields in their order")]
fn image(reading: &mut Reading, at: usize, data: Range<usize>) -> Result<Image, Error> {
    let bytes = reading.bytes;
    // The length the header announces goes past the end of a file cut short: its first blocks are still read
    let data = data.start..data.end.min(bytes.len());
    let mut h = Fields { bytes, at: at + 333 };

    if reading.older && field(bytes, at + 284, 6)? == DOWNGRADED_BY_EVENT {
        h.skip(40);
    }

    let rows = h.number(8)?;
    let columns = h.number(8)?;

    h.skip(3);

    let representation = h.text(8)?.to_owned();

    h.skip(8 + 2 + 1);

    let coordinates = h.text(1)?;
    let mut corners = None;

    // None: a space, `N` in NITF 2.0 (which is UTM's northern hemisphere in 2.1). 2.0's `C`, geocentric latitudes, gives
    // no corners: up to 20 km from the geodetic ones they would be taken for
    if !coordinates.is_empty() && (!reading.older || coordinates != "N") {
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

    if matches!(compression.as_str(), "NC" | "NM") && bits_per_pixel != 8 {
        return Err(Error::BitsPerPixel(bits_per_pixel));
    }

    // The bands laid one after the other: a block of each, up to the three that are drawn
    let bands_apart = mode == "S";
    let blocks = blocks_per_row * blocks_per_column;
    let listed_blocks = if bands_apart { blocks * bands.min(3) } else { blocks };

    reading.blocks_left = reading.blocks_left.checked_sub(listed_blocks).ok_or(Error::Truncated)?;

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
            let location = reading.rpf_location.ok_or(Error::NoRpfSections)?;
            let frame = rpf_frame(bytes, location, blocks)?.ok_or(Error::NoRpfSections)?;

            image.corners = Some(frame.corners);
            image.corners_at_pixel_centers = false;
            image.rpf_tables = Some(frame.tables);
            image.block_offsets = frame.offsets;
        }
        "C3" | "M3" => {
            let listed = if masked {
                mask(bytes, data.start, blocks)?.offsets
            } else {
                None
            };

            image.block_offsets = listed.unwrap_or_else(|| jpeg_offsets(bytes, data, blocks));
        }
        _ => {
            let Mask { data_at, offsets } = if masked {
                mask(bytes, data.start, listed_blocks)?
            } else {
                Mask {
                    data_at: data.start,
                    offsets: None,
                }
            };
            let block_bytes =
                block_width
                    .saturating_mul(block_height)
                    .saturating_mul(if bands_apart { 1 } else { bands });

            image.block_offsets = offsets.unwrap_or_else(|| {
                (0..listed_blocks)
                    .map(|i| data_at.checked_add(i.checked_mul(block_bytes)?))
                    .collect()
            });
        }
    }

    Ok(image)
}

impl File {
    /// A NITF file's images, read from its whole bytes
    ///
    /// # Errors
    ///
    /// The bytes are not a NITF file's, are of a version not read, or end before the first image's data. In a file cut
    /// further on, the images after the cut are errors, those before it are read
    pub fn parse(bytes: &[u8]) -> Result<Self, Error> {
        let version = match bytes.get(..4) {
            Some(b"NITF" | b"NSIF") => text(bytes, 4, 5)?.to_owned(),
            _ => return Err(Error::NotNitf),
        };
        let older = match (&bytes[..4], version.as_str()) {
            (b"NITF", "02.10") | (b"NSIF", "01.00") => false,
            (b"NITF", "02.00") => true,
            _ => return Err(Error::Version(version)),
        };
        // The header's length, after the security fields
        let lengths_at = if older && field(bytes, 280, 6)? == DOWNGRADED_BY_EVENT {
            354 + 40
        } else {
            354
        };
        let header_length = number(bytes, lengths_at, 6)?;
        let count = number(bytes, lengths_at + 6, 3)?;
        let images_at = lengths_at + 9;
        // The file header's extensions, after the other segments' lengths: `RPFHDR`, where a CADRG or CIB frame keeps
        // its location section
        let mut h = Fields {
            bytes,
            at: images_at + 16 * count,
        };
        // Bytes of lengths for each graphic, label (in 2.0; a reserved count since), text, data extension and reserved
        // extension
        let lengths_of_segments = if older { [10, 7, 9, 13, 11] } else { [10, 0, 9, 13, 11] };

        for lengths in lengths_of_segments {
            let segments = h.number(3)?;

            h.skip(lengths * segments);
        }

        // The user-defined header, then the extended one: either may hold it
        let mut rpf_location = None;

        for _ in 0..2 {
            let length = h.number(5)?;

            // After the number of the segment its end overflows into
            if length > 3 && rpf_location.is_none() {
                rpf_location = rpf_header(bytes, h.at + 3, length - 3)?;
            }
            h.skip(length);
        }

        let mut reading = Reading {
            bytes,
            older,
            rpf_location,
            blocks_left: bytes.len(),
        };
        let mut at = header_length;
        let mut images = Vec::with_capacity(count);

        for i in 0..count {
            let subheader = number(bytes, images_at + 16 * i, 6)?;
            let data = number(bytes, images_at + 6 + 16 * i, 10)?;
            let data_at = at.saturating_add(subheader);
            let end = data_at.saturating_add(data);

            images.push(match image(&mut reading, at, data_at..end) {
                Err(error @ Error::Truncated) if i == 0 => return Err(error),
                read => read,
            });
            at = end;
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
    /// The value of the pixels without an image, transparent
    empty: Option<u8>,
}

/// The value of a CADRG frame's pixels without an image, after its 216 colors: black in a palette of 217, as GDAL reads
/// it (<https://github.com/OSGeo/gdal/blob/v3.10.0/frmts/nitf/nitfimage.c#L1078>)
const CADRG_EMPTY: u8 = 216;

impl<'a> Palette<'a> {
    fn new(bytes: &'a [u8], image: &Image) -> Self {
        let table = |i: usize| image.luts.get(i).and_then(|range| bytes.get(range.clone()));
        let tables = match image.luts.len() {
            0 => None,
            1 | 2 => table(0).map(|grey| [grey; 3]),
            _ => table(0).zip(table(1)).zip(table(2)).map(|((r, g), b)| [r, g, b]),
        };

        tables.map_or(
            Self {
                tables: None,
                empty: None,
            },
            |tables| Self::of(tables, image.rpf_tables.is_some()),
        )
    }

    /// The colors of three tables, a CADRG frame's (`is_cadrg`) or not
    fn of(tables: [&'a [u8]; 3], is_cadrg: bool) -> Self {
        let has_empty = |table: &[u8]| table.len() == usize::from(CADRG_EMPTY) + 1 && table.ends_with(&[0]);

        Self {
            tables: Some(tables),
            empty: (is_cadrg && tables.into_iter().all(has_empty)).then_some(CADRG_EMPTY),
        }
    }

    fn color(&self, value: u8) -> [u8; 4] {
        let Some([r, g, b]) = self.tables else {
            return [value, value, value, 255];
        };

        if self.empty == Some(value) {
            return [0; 4];
        }

        let at = |table: &[u8]| table.get(usize::from(value)).copied().unwrap_or(0);

        [at(r), at(g), at(b), 255]
    }
}

impl Image {
    /// Block `index`'s pixels (rows of blocks from the top, each from the left) as RGBA, `block_width` ×
    /// `block_height`; none where the block is missing, or is not read (cut short, too large, a JPEG image that does
    /// not decode)
    #[must_use]
    pub fn block_pixels(&self, bytes: &[u8], index: usize) -> Option<Vec<u8>> {
        let offset = (*self.block_offsets.get(index)?)?;

        match self.compression.as_str() {
            "C3" | "M3" => self.jpeg_pixels(bytes, offset),
            "C4" | "M4" => self.rpf_pixels(bytes, offset),
            _ => self.plain_pixels(bytes, index, offset),
        }
    }

    /// Block `index`'s pixels, uncompressed, its first sample at `offset`
    fn plain_pixels(&self, bytes: &[u8], index: usize, offset: usize) -> Option<Vec<u8>> {
        let width = self.block_width;
        let size = bounds::decoded_size(&[width, self.block_height, 4]).ok()?;
        let pixels = size / 4;

        // From a band's sample to its next one along the row, and from one row to the next: as GDAL computes them
        // (`nPixelOffset` and `nLineOffset` of its `frmts/nitf/nitfimage.c`)
        let (pixel_step, row_step) = match self.mode.as_str() {
            "P" => (self.bands, width.checked_mul(self.bands)?),
            "R" => (1, width.checked_mul(self.bands)?),
            _ => (1, width),
        };
        let last_sample = (self.block_height.checked_sub(1)?)
            .checked_mul(row_step)?
            .checked_add(width.checked_sub(1)?.checked_mul(pixel_step)?)?;
        // A band's samples, from its first one in the block to its last
        let band_from = |start: usize| field(bytes, start, last_sample.checked_add(1)?).ok();
        let mut out = Vec::with_capacity(size);

        // One band, or the first of two: grey, or colors through its look-up tables
        if self.bands < 3 {
            let palette = Palette::new(bytes, self);
            let values = band_from(offset)?;

            for row in 0..self.block_height {
                for column in 0..width {
                    out.extend_from_slice(&palette.color(values[row * row_step + column * pixel_step]));
                }
            }

            return Some(out);
        }

        let [red_at, green_at, blue_at] = match self.mode.as_str() {
            "P" => [offset, offset + 1, offset + 2],
            "R" => [offset, offset + width, offset + 2 * width],
            "S" => {
                let blocks = self.blocks_per_row * self.blocks_per_column;
                let band = |b: usize| *self.block_offsets.get(b * blocks + index)?;

                [offset, band(1)?, band(2)?]
            }
            _ => [offset, offset + pixels, offset + 2 * pixels],
        };
        let (red, green, blue) = (band_from(red_at)?, band_from(green_at)?, band_from(blue_at)?);

        for row in 0..self.block_height {
            for column in 0..width {
                let at = row * row_step + column * pixel_step;

                out.extend_from_slice(&[red[at], green[at], blue[at], 255]);
            }
        }

        Some(out)
    }

    /// A subframe's pixels of a CADRG or CIB frame: each code of 12 bits a 4 × 4 kernel, its row `t` in table `t`
    fn rpf_pixels(&self, bytes: &[u8], offset: usize) -> Option<Vec<u8>> {
        let tables = self.rpf_tables.as_ref()?;
        let width = RPF_CODES * 4;

        if (self.block_width, self.block_height) != (width, width) {
            return None;
        }

        let codes = field(bytes, offset, RPF_SUBFRAME_BYTES).ok()?;
        let kernels = [
            bytes.get(tables[0].clone())?,
            bytes.get(tables[1].clone())?,
            bytes.get(tables[2].clone())?,
            bytes.get(tables[3].clone())?,
        ];
        let palette = Palette::new(bytes, self);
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

        decoder.decode_headers().ok()?;

        let info = decoder.info()?;
        let (width, height) = (usize::from(info.width), usize::from(info.height));
        let block_size = bounds::decoded_size(&[self.block_width, self.block_height, 4]).ok()?;

        bounds::decoded_size(&[width, height, 4]).ok()?;
        // A height told after the image (a DNL marker) is 0 here: the decoder would make room for its tallest image
        if width == 0 || height == 0 {
            return None;
        }

        let pixels = decoder.decode().ok()?;

        if (width, height) == (self.block_width, self.block_height) {
            return Some(pixels);
        }

        let mut out = vec![0; block_size];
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
    use super::{CADRG_EMPTY, Palette, corner};

    #[test]
    fn the_value_after_the_216_colors_of_a_cadrg_frame_is_transparent() {
        let mut table = [7; 217];

        table[216] = 0;

        let of = |table: &'static [u8], rpf| Palette::of([table; 3], rpf);
        let table: &'static [u8] = Vec::leak(table.to_vec());

        assert_eq!(of(table, true).color(CADRG_EMPTY), [0; 4]);
        assert_eq!(of(table, true).color(215), [7, 7, 7, 255]);
        assert_eq!(of(table, false).color(CADRG_EMPTY), [0, 0, 0, 255], "not a CADRG frame");
        assert_eq!(
            of(&table[..216], true).color(215),
            [7, 7, 7, 255],
            "no value after the colors"
        );
    }

    #[test]
    fn corners_are_read_in_degrees_minutes_seconds_and_in_decimal_degrees() {
        let [lon, lat] = corner("445500N0063630E", false);

        assert!((lon - (6.0 + 36.0 / 60.0 + 30.0 / 3600.0)).abs() < 1e-12);
        assert!((lat - (44.0 + 55.0 / 60.0)).abs() < 1e-12);
        assert_eq!(corner("123456S1234567W", false)[0].signum(), -1.0);
        assert_eq!(corner("-44.934+006.592", true), [6.592, -44.934]);
    }
}
