//! The LAZ chunk of a COPC node decompressed into its point records: LAS 1.4 layered compression (point formats 6 to
//! 8, their colors, near infrared and extra bytes), by the `laz` crate. A chunk is decompressed alone: its point count
//! is known from the hierarchy, its layers from its first bytes. And a whole LAS or LAZ file (an EPT node: LAS 1.0 to
//! 1.4, point formats 0 to 3 or 6 to 8), its header read for its records' layout.

use crate::las::Header;
use crate::points::Layout;
use laz::record::{LayeredPointRecordDecompressor, RecordDecompressor};
use laz::{LasZipDecompressor, LazItemType, LazVlr};
use std::io::Cursor;

/// Points a chunk may hold: past it, refused before anything is allocated (COPC writers make chunks of a few hundred
/// thousand points at most)
pub const MAX_POINTS: usize = 1 << 22;

/// Decompresses the `count` point records of a chunk (`record_length` bytes each), compressed as the data of the LAZ
/// VLR `vlr` says
///
/// # Errors
///
/// Errors when `count` is past `MAX_POINTS`, on a malformed LAZ VLR, items other than the layered ones of
/// point formats 6 to 8, a record size other than `record_length`, or a chunk that does not decompress (one
/// shorter than its `count` points included)
pub fn decompress(chunk: &[u8], vlr: &[u8], record_length: usize, count: usize) -> Result<Vec<u8>, String> {
    if count > MAX_POINTS {
        return Err(format!("chunk of {count} points: more than {MAX_POINTS}"));
    }

    let vlr = LazVlr::read_from(vlr).map_err(|e| format!("LAZ VLR: {e}"))?;

    if vlr.items().first().map(laz::LazItem::item_type) != Some(LazItemType::Point14) {
        return Err("LAZ chunks of COPC are layered (point formats 6 to 8)".into());
    }

    let size = usize::try_from(vlr.items_size()).unwrap_or(usize::MAX);

    if size != record_length {
        return Err(format!("LAZ records of {size} bytes, the header says {record_length}"));
    }

    // The chunk's own count, after its first point stored whole: the hierarchy's must be it, else its records would be
    // allocated (up to gigabytes) before a short chunk fails
    let held = chunk
        .get(record_length..record_length + 4)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize);

    if held != Some(count) {
        return Err(format!("a chunk of {held:?} points, the hierarchy says {count}"));
    }

    let mut decompressor = LayeredPointRecordDecompressor::new(Cursor::new(chunk));

    decompressor
        .set_fields_from(vlr.items())
        .map_err(|e| format!("LAZ items: {e}"))?;

    // A chunk ends where its points do: a chunk shorter than its count is an error (end of data)
    let mut out = vec![0; count.checked_mul(record_length).ok_or("a chunk too large")?];

    decompressor
        .decompress_many(&mut out)
        .map_err(|e| format!("LAZ chunk: {e}"))?;

    Ok(out)
}

/// The point records of a whole LAS or LAZ file and their layout: the header's format, record length, scale and
/// offset; the points after the VLRs, decompressed as its LAZ VLR (`laszip encoded`) says when its format has the
/// compression bit
///
/// # Errors
///
/// Errors on a malformed header or VLRs, a point format other than 0 to 3 or 6 to 8, more points than `MAX_POINTS`,
/// a compressed file without its LAZ VLR, or points that do not decompress (or fall short)
pub fn decompress_file(bytes: &[u8]) -> Result<(Layout, Vec<u8>), String> {
    let header = Header::parse(bytes)?;
    let layout = Layout::parse(
        &Layout {
            format: header.point_format,
            record_length: usize::from(header.record_length),
            scale: header.scale,
            offset: header.offset,
        }
        .numbers(),
    )?;
    let count = usize::try_from(header.point_count).unwrap_or(usize::MAX);

    if count > MAX_POINTS {
        return Err(format!("a file of {count} points: more than {MAX_POINTS}"));
    }

    let length = count.checked_mul(layout.record_length).ok_or("a file too large")?;
    let start = header.point_data_offset as usize;
    let mut out = vec![0; length];

    // Bit 7 of the format byte: the points are LAZ
    if bytes.get(104).is_some_and(|f| f & 0x80 == 0) {
        out.copy_from_slice(
            bytes
                .get(start..start + length)
                .ok_or("a LAS file shorter than its points")?,
        );

        return Ok((layout, out));
    }

    let vlrs = header.vlrs(bytes)?;
    let vlr = vlrs
        .iter()
        .find(|v| v.user == "laszip encoded" && v.record == 22204)
        .ok_or("a LAZ file without its LAZ VLR")?;
    let vlr = LazVlr::read_from(vlr.data).map_err(|e| format!("LAZ VLR: {e}"))?;
    let mut source = Cursor::new(bytes);

    source.set_position(u64::from(header.point_data_offset));

    let mut decompressor = LasZipDecompressor::new(source, vlr).map_err(|e| format!("LAZ: {e}"))?;

    decompressor
        .decompress_many(&mut out)
        .map_err(|e| format!("LAZ points: {e}"))?;

    Ok((layout, out))
}

#[cfg(test)]
mod tests;
