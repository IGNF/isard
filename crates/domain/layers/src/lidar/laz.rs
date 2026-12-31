//! Domain · lidar — LAZ decompressed into LAS point records (feature `laz`); does not know where the bytes come from or
//! how the points are drawn. The LAZ chunk of a COPC node decompressed into its point records: LAS 1.4 layered
//! compression (point formats 6 to 8, their colors, near infrared and extra bytes), by the `laz` crate. A chunk is
//! decompressed alone: its point count is known from the hierarchy, its layers from its first bytes. And a whole LAS or
//! LAZ file (an EPT node: LAS 1.0 to 1.4, point formats 0 to 3 or 6 to 8), its header read for its records' layout.

use crate::lidar::las::Header;
use crate::lidar::points::{Layout, MAX_POINTS};
use laz::record::{LayeredPointRecordDecompressor, RecordDecompressor};
use laz::{LasZipDecompressor, LazItemType, LazVlr};
use std::io::Cursor;

/// Points of a LAZ file decompressed at a time: room is made for its points as they come, a header saying more of them
/// than the file holds stopped there. The nodes of an EPT hold fewer (tens of thousands): one block, no copy
const BLOCK: usize = 1 << 17;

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

    check_record_length(&vlr, record_length)?;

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

/// An error unless the items of a LAZ VLR make records of the header's `record_length` bytes: the points would be cut in
/// the wrong places
fn check_record_length(vlr: &LazVlr, record_length: usize) -> Result<(), String> {
    let size = usize::try_from(vlr.items_size()).unwrap_or(usize::MAX);

    if size == record_length {
        Ok(())
    } else {
        Err(format!("LAZ records of {size} bytes, the header says {record_length}"))
    }
}

/// The point records of a whole LAS or LAZ file and their layout: the header's format, record length, scale and
/// offset; the points after the VLRs, decompressed as its LAZ VLR (`laszip encoded`) says when its format has the
/// compression bit
///
/// # Errors
///
/// Errors on a malformed header or VLRs, a point format other than 0 to 3 or 6 to 8, more points than `MAX_POINTS`,
/// a compressed file without its LAZ VLR or whose VLR says records of another size, or points that do not decompress
/// (or fall short)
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

    if !header.compressed {
        let records = bytes
            .get(start..)
            .and_then(|points| points.get(..length))
            .ok_or("a LAS file shorter than its points")?;

        return Ok((layout, records.to_vec()));
    }

    let vlrs = header.vlrs(bytes)?;
    let vlr = vlrs
        .iter()
        .find(|v| v.user == "laszip encoded" && v.record == 22204)
        .ok_or("a LAZ file without its LAZ VLR")?;
    let vlr = LazVlr::read_from(vlr.data).map_err(|e| format!("LAZ VLR: {e}"))?;

    check_record_length(&vlr, layout.record_length)?;

    let mut source = Cursor::new(bytes);

    source.set_position(u64::from(header.point_data_offset));

    let mut decompressor = LasZipDecompressor::new(source, vlr).map_err(|e| format!("LAZ: {e}"))?;

    let mut out = Vec::new();

    while out.len() < length {
        let from = out.len();

        out.resize(length.min(from + BLOCK * layout.record_length), 0);
        decompressor
            .decompress_many(&mut out[from..])
            .map_err(|e| format!("LAZ points: {e}"))?;
    }

    Ok((layout, out))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lidar::copc::{Copc, Head};
    use crate::lidar::las::i32_at;
    use laz::LazItemRecordBuilder;
    use laz::record::{LayeredPointRecordCompressor, RecordCompressor};

    /// A node of the USGS's EPT of Los Angeles (2016): LAZ of LAS 1.2, point format 1 with 5 extra bytes, 13 points
    const EPT_NODE: &[u8] = include_bytes!("../../data/lidar/ept_usgs_2-0-2-2.laz");

    #[test]
    fn decompresses_a_whole_laz_file_of_las_1_2() {
        let (layout, records) = decompress_file(EPT_NODE).unwrap();

        assert_eq!((layout.format, layout.record_length), (1, 33));
        assert_eq!(records.len(), 13 * 33);

        // In the EPT's cube (Web Mercator metres, the cube's bounds of its ept.json)
        records.chunks(33).for_each(|r| {
            let [x, y, z] =
                [0, 1, 2].map(|i| f64::from(i32_at(r, i * 4).unwrap()) * layout.scale[i] + layout.offset[i]);

            assert!((-13_271_559.0..=-13_064_831.0).contains(&x), "{x}");
            assert!((3_934_093.0..=4_140_821.0).contains(&y), "{y}");
            assert!((-102_275.0..=104_453.0).contains(&z), "{z}");
        });
        // Cut short: an error, not a panic
        assert!(decompress_file(&EPT_NODE[..EPT_NODE.len() - 200]).is_err());
        assert!(decompress_file(&EPT_NODE[..100]).is_err());

        // Records of 34 bytes said (the header's bytes 105 and 106), the LAZ items make 33
        let mut longer = EPT_NODE.to_vec();

        longer[105] = 34;
        assert_eq!(
            decompress_file(&longer).err().as_deref(),
            Some("LAZ records of 33 bytes, the header says 34")
        );

        // Four million points said, 13 there: an error once they run out
        let mut many = EPT_NODE.to_vec();

        many[107..111].copy_from_slice(&(MAX_POINTS as u32).to_le_bytes());
        assert!(decompress_file(&many).is_err());
    }

    fn head(bytes: &[u8]) -> Copc {
        match Copc::parse(bytes).unwrap() {
            Head::Ready(copc) => *copc,
            Head::More(_) => panic!("the whole head is there"),
        }
    }

    /// The coordinates of a record (CRS units)
    fn xyz(record: &[u8], copc: &Copc) -> [f64; 3] {
        let h = &copc.header;

        [0, 1, 2].map(|i| f64::from(i32_at(record, i * 4).unwrap()) * h.scale[i] + h.offset[i])
    }

    /// Decodes a chunk of a fixture and checks every point lies in its node's cube
    fn decode_within(header: &[u8], chunk: &[u8], key: [u32; 4], count: usize) -> (Copc, Vec<u8>) {
        let copc = head(header);
        let length = usize::from(copc.header.record_length);
        let records = decompress(chunk, &copc.laz, length, count).unwrap();

        assert_eq!(records.len(), count * length);

        let [depth, x, y, z] = key;
        let (min, side) = crate::lidar::copc::Key { depth, x, y, z }.cube(&copc.info);

        for r in records.chunks(length) {
            let p = xyz(r, &copc);

            for i in 0..3 {
                assert!(
                    p[i] >= min[i] - 0.01 && p[i] <= min[i] + side + 0.01,
                    "{p:?} out of {min:?} + {side}"
                );
            }
        }

        (copc, records)
    }

    #[test]
    fn decodes_lidar_hd_chunks() {
        // Notre-Dame de Paris, IGN LiDAR HD (Licence Ouverte), point format 6 with its classes
        let header = include_bytes!("../../data/lidar/paris_header.bin");
        let (_, records) = decode_within(
            header,
            include_bytes!("../../data/lidar/paris_4-4-10-1.laz"),
            [4, 4, 10, 1],
            1543,
        );
        let classes: std::collections::BTreeSet<u8> = records.chunks(30).map(|r| r[16]).collect();

        // A roof of the cathedral: buildings (the classes of LiDAR HD: ground, vegetation, buildings, water, bridges,
        // 64 and up)
        assert_eq!(classes.into_iter().collect::<Vec<_>>(), [6]);
        assert!(records.chunks(30).any(|r| u16::from_le_bytes([r[12], r[13]]) > 0));
        decode_within(
            header,
            include_bytes!("../../data/lidar/paris_4-12-5-0.laz"),
            [4, 12, 5, 0],
            76,
        );
        decode_within(
            header,
            include_bytes!("../../data/lidar/paris_5-23-24-1.laz"),
            [5, 23, 24, 1],
            104,
        );
    }

    #[test]
    fn decodes_colors_of_format_7() {
        // Autzen (the COPC sample), point format 7: 16-bit colors
        let (_, records) = decode_within(
            include_bytes!("../../data/lidar/autzen_header.bin"),
            include_bytes!("../../data/lidar/autzen_5-16-2-1.laz"),
            [5, 16, 2, 1],
            121,
        );
        let red_max = records
            .chunks(36)
            .map(|r| u16::from_le_bytes([r[30], r[31]]))
            .max()
            .unwrap();

        assert!(red_max > 255, "16-bit colors: {red_max}");
    }

    /// A chunk compressed here: `count` records of point format 8 (with near infrared)
    fn compressed(count: usize) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
        let items = LazItemRecordBuilder::default_for_point_format_id(8, 0).unwrap();
        let vlr = LazVlr::from_laz_items(items);
        let mut vlr_bytes = Vec::new();

        vlr.write_to(&mut vlr_bytes).unwrap();

        let length = vlr.items_size() as usize;
        let mut records = vec![0u8; count * length];

        for (i, r) in records.chunks_mut(length).enumerate() {
            r[0..4].copy_from_slice(&(i as i32 * 100).to_le_bytes());
            r[4..8].copy_from_slice(&(-(i as i32)).to_le_bytes());
            r[8..12].copy_from_slice(&7i32.to_le_bytes());
            r[12..14].copy_from_slice(&(i as u16 * 3).to_le_bytes());
            r[14] = 0x11;
            r[16] = (i % 20) as u8;
            r[30..32].copy_from_slice(&65535u16.to_le_bytes());
            r[36..38].copy_from_slice(&1234u16.to_le_bytes());
        }

        let mut compressor = LayeredPointRecordCompressor::new(Cursor::new(Vec::new()));

        compressor.set_fields_from(vlr.items()).unwrap();
        compressor.compress_many(&records).unwrap();
        compressor.done().unwrap();

        (compressor.into_inner().into_inner(), vlr_bytes, records)
    }

    #[test]
    fn decodes_format_8_as_compressed() {
        let (chunk, vlr, records) = compressed(500);

        assert_eq!(decompress(&chunk, &vlr, 38, 500).unwrap(), records);
        // The wrong record length, a count past the limit: errors before anything is decoded
        assert!(decompress(&chunk, &vlr, 30, 500).is_err());
        assert!(decompress(&chunk, &vlr, 38, MAX_POINTS + 1).is_err());
    }

    #[test]
    fn broken_chunks_are_errors() {
        let (chunk, vlr, _) = compressed(200);

        // Cut short, or more points asked for than it holds
        assert!(decompress(&chunk[..chunk.len() / 3], &vlr, 38, 200).is_err());
        assert!(decompress(&chunk[..3], &vlr, 38, 200).is_err());
        assert!(decompress(&[], &vlr, 38, 10).is_err());
        assert!(decompress(&chunk, &vlr[..10], 38, 200).is_err());
        // More points than the chunk's own count: refused before its records are allocated
        assert!(
            decompress(&chunk, &vlr, 38, 201)
                .unwrap_err()
                .contains("the hierarchy says")
        );
    }
}
