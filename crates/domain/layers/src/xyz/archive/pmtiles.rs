//! `PMTiles` v3 archives, each one file of tiles read by range requests, as Protomaps specifies them
//! (<https://github.com/protomaps/PMTiles/blob/fb83b768c4f5e42c1c4f083cbee7157a8ad4918a/spec/v3/spec.md>). The header
//! and the root directory come in the first request, the leaf directories as needed (`LEAVES` kept), each tile in its
//! own range; gzip through `flate2`.

use super::gunzip;
use crate::xyz::kept::{Kept, Once};
use isard_graphic_engine::formats::bytes::ReadBytes;
use std::rc::Rc;

/// Bytes of the header
const HEADER: usize = 127;
/// The header and the root directory lie within the first 16 KB of the file (the specification's promise)
pub(super) const FIRST: u64 = 16_384;
/// Leaf directories kept, the least recently used let go first
const LEAVES: usize = 64;
/// Levels of leaf directories followed at most, as `PMTiles`' own JavaScript reader does; the specification sets no
/// bound and discourages more than one
const LEAF_DEPTH: usize = 3;

/// The header of an archive
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Header {
    /// Where the root directory is, and its length (bytes)
    pub root_directory: (u64, u64),
    /// Where the JSON metadata is, and its length
    pub metadata: (u64, u64),
    /// Where the leaf directories start, and their length
    pub leaf_directories: (u64, u64),
    /// Where the tiles' bytes start, and their length
    pub tile_data: (u64, u64),
    /// How the directories and the metadata are compressed: 0 unknown, 1 none, 2 gzip (3 brotli and 4 zstd not read)
    pub internal_compression: u8,
    /// How the tiles are compressed, the same numbers
    pub tile_compression: u8,
    /// What its tiles are: 0 unknown, 1 MVT, 2 PNG, 3 JPEG, 4 `WebP`, 5 AVIF
    pub tile_type: u8,
    /// Its shallowest level
    pub min_zoom: u8,
    /// Its deepest level
    pub max_zoom: u8,
    /// `[west, south, east, north]`, degrees
    pub bounds: [f64; 4],
    /// `[longitude, latitude, level]` of its center
    pub center: [f64; 3],
}

impl Header {
    /// The header in the archive's first bytes
    ///
    /// # Errors
    ///
    /// Not a `PMTiles` archive, or of another version than 3
    pub fn read(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() < HEADER || &bytes[..7] != b"PMTiles" {
            return Err("not a PMTiles archive".to_owned());
        }
        if bytes[7] != 3 {
            return Err(format!("PMTiles version {} (only 3 is read)", bytes[7]));
        }

        let u64_at = |at: usize| u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap_or_default());
        let degrees = |at: usize| f64::from(i32::from_le_bytes(bytes[at..at + 4].try_into().unwrap_or_default())) / 1e7;

        Ok(Self {
            root_directory: (u64_at(8), u64_at(16)),
            metadata: (u64_at(24), u64_at(32)),
            leaf_directories: (u64_at(40), u64_at(48)),
            tile_data: (u64_at(56), u64_at(64)),
            internal_compression: bytes[97],
            tile_compression: bytes[98],
            tile_type: bytes[99],
            min_zoom: bytes[100],
            max_zoom: bytes[101],
            bounds: [degrees(102), degrees(106), degrees(110), degrees(114)],
            center: [degrees(119), degrees(123), f64::from(bytes[118])],
        })
    }
}

/// An entry of a directory: a run of `run_length` tiles from `tile_id`, or a leaf directory (`run_length` 0); where its
/// bytes are, from the tiles' (or the leaf directories') start
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Entry {
    /// The first tile it holds
    pub tile_id: u64,
    /// Where its bytes start
    pub offset: u64,
    /// How many bytes
    pub length: u64,
    /// Tiles of the same bytes from `tile_id` on; 0: a leaf directory
    pub run_length: u64,
}

/// `from` + `by`, both read from the file: an error past what 64 bits hold
fn place(from: u64, by: u64) -> Result<u64, String> {
    from.checked_add(by)
        .ok_or_else(|| "a PMTiles directory out of its archive".to_owned())
}

/// The tiles before level `z`: (4^z - 1) / 3
const fn level_start(z: u8) -> u64 {
    ((1u64 << (2 * z)) - 1) / 3
}

/// The tile id of z/x/y: the tiles of the shallower levels, then the position along the level's Hilbert curve; None
/// past level 26 or outside the level
#[must_use]
pub(super) fn tile_id(z: u8, x: u32, y: u32) -> Option<u64> {
    let side = 1u64.checked_shl(u32::from(z)).filter(|_| z <= 26)?;
    let (mut x, mut y) = (u64::from(x), u64::from(y));

    if x >= side || y >= side {
        return None;
    }

    let mut position = 0;
    let mut step = side / 2;

    while step >= 1 {
        let rx = u64::from(x & step > 0);
        let ry = u64::from(y & step > 0);

        position += step * step * ((3 * rx) ^ ry);
        // The quadrant turned so that the curve goes on in it; only the bits under `step` matter from here on, so the
        // subtraction wraps (as the specification's two's complement code does)
        if ry == 0 {
            if rx == 1 {
                x = (step - 1).wrapping_sub(x);
                y = (step - 1).wrapping_sub(y);
            }
            std::mem::swap(&mut x, &mut y);
        }
        step /= 2;
    }

    Some(level_start(z) + position)
}

/// A directory's entries, decompressed bytes: its count, then each column of its entries in turn, as varints
///
/// # Errors
///
/// A directory cut short or larger than its bytes
pub(super) fn read_directory(bytes: &[u8]) -> Result<Vec<Entry>, String> {
    let mut at = 0;
    let mut next = || -> Result<u64, String> {
        let mut value = 0u64;

        for shift in (0..64).step_by(7) {
            let byte = *bytes.get(at).ok_or("PMTiles directory cut short")?;

            at += 1;
            value |= u64::from(byte & 0x7f) << shift;
            if byte < 0x80 {
                return Ok(value);
            }
        }

        Err("PMTiles varint too long".to_owned())
    };
    let count = next()?;

    if count > bytes.len() as u64 {
        return Err("PMTiles directory larger than its bytes".to_owned());
    }

    let mut entries = Vec::with_capacity(count as usize);
    let mut tile_id = 0;

    for _ in 0..count {
        tile_id = place(tile_id, next()?)?;
        entries.push(Entry {
            tile_id,
            offset: 0,
            length: 0,
            run_length: 1,
        });
    }
    for entry in &mut entries {
        entry.run_length = next()?;
    }
    for entry in &mut entries {
        entry.length = next()?;
    }
    for i in 0..entries.len() {
        let value = next()?;

        // 0 after the first: right after the previous entry's bytes
        entries[i].offset = match (value, i.checked_sub(1)) {
            (0, Some(previous)) => place(entries[previous].offset, entries[previous].length)?,
            _ => value.saturating_sub(1),
        };
    }

    Ok(entries)
}

/// The entry holding a tile id: its run of tiles, or the leaf directory it falls in; None if none does
#[must_use]
pub(super) fn find_entry(entries: &[Entry], id: u64) -> Option<Entry> {
    let below = entries.partition_point(|entry| entry.tile_id <= id);
    let entry = *entries.get(below.checked_sub(1)?)?;

    (entry.run_length == 0 || id - entry.tile_id < entry.run_length).then_some(entry)
}

/// Bytes as stored, decompressed: 0 (unknown) and 1 as they are, 2 gzip
fn decompressed(bytes: Vec<u8>, compression: u8) -> Result<Vec<u8>, String> {
    match compression {
        0 | 1 => Ok(bytes),
        2 => gunzip(&bytes),
        3 => Err("PMTiles compression brotli is not read (gzip only)".to_owned()),
        4 => Err("PMTiles compression zstd is not read (gzip only)".to_owned()),
        other => Err(format!("PMTiles compression {other} is not known")),
    }
}

/// A `PMTiles` archive: what was read of it (its header, its root directory, the last leaf directories)
pub(super) struct Pmtiles {
    head: Once<Rc<(Header, Vec<Entry>)>, String>,
    /// By where they start in the file: the tiles of a first view share theirs
    leaves: Kept<u64, Rc<[Entry]>, String>,
}

impl Default for Pmtiles {
    fn default() -> Self {
        Self {
            head: Once::default(),
            leaves: Kept::new(LEAVES),
        }
    }
}

impl Pmtiles {
    /// Its header and root directory, read the first time
    async fn head(&self, bytes: &impl ReadBytes) -> Result<Rc<(Header, Vec<Entry>)>, String> {
        self.head
            .get_or_load(async {
                let first = bytes.read_bytes(0, FIRST).await?;
                let header = Header::read(&first)?;
                let (offset, length) = header.root_directory;
                let end = place(offset, length)?;
                let root = match (usize::try_from(offset), usize::try_from(end)) {
                    (Ok(offset), Ok(end)) if end <= first.len() => first[offset..end].to_vec(),
                    _ => bytes.read_bytes(offset, length).await?,
                };
                let root = read_directory(&decompressed(root, header.internal_compression)?)?;

                Ok(Rc::new((header, root)))
            })
            .await
    }

    /// Its header
    ///
    /// # Errors
    ///
    /// The archive could not be read, or is not a `PMTiles` archive
    pub async fn header(&self, bytes: &impl ReadBytes) -> Result<Header, String> {
        Ok(self.head(bytes).await?.0.clone())
    }

    /// Its JSON metadata (`vector_layers`, `attribution`, `name`…), as text; `{}` when it has none
    ///
    /// # Errors
    ///
    /// The archive could not be read
    pub async fn metadata(&self, bytes: &impl ReadBytes) -> Result<String, String> {
        let head = self.head(bytes).await?;
        let (offset, length) = head.0.metadata;

        if length == 0 {
            return Ok("{}".to_owned());
        }

        let text = decompressed(bytes.read_bytes(offset, length).await?, head.0.internal_compression)?;

        String::from_utf8(text).map_err(|_| "PMTiles metadata not UTF-8".to_owned())
    }

    /// A leaf directory, at `offset` from the leaf directories' start
    async fn leaf(&self, bytes: &impl ReadBytes, header: &Header, entry: Entry) -> Result<Rc<[Entry]>, String> {
        let offset = place(header.leaf_directories.0, entry.offset)?;

        self.leaves
            .get(offset, async {
                let raw = bytes.read_bytes(offset, entry.length).await?;

                Ok(read_directory(&decompressed(raw, header.internal_compression)?)?.into())
            })
            .await
    }

    /// The bytes of tile z/x/y, decompressed (a vector tile ungzipped); None where the archive has none
    ///
    /// # Errors
    ///
    /// The archive could not be read, or its directories are nested too deep
    pub async fn tile(&self, bytes: &impl ReadBytes, z: u8, x: u32, y: u32) -> Result<Option<Vec<u8>>, String> {
        let head = self.head(bytes).await?;
        let (header, root) = (&head.0, &head.1);

        if z < header.min_zoom || z > header.max_zoom {
            return Ok(None);
        }

        let Some(id) = tile_id(z, x, y) else {
            return Ok(None);
        };
        let mut leaf: Option<Rc<[Entry]>> = None;

        for _ in 0..=LEAF_DEPTH {
            let entries = leaf.as_deref().unwrap_or(root);
            let Some(entry) = find_entry(entries, id) else {
                return Ok(None);
            };

            if entry.run_length > 0 {
                let raw = bytes
                    .read_bytes(place(header.tile_data.0, entry.offset)?, entry.length)
                    .await?;

                return decompressed(raw, header.tile_compression).map(Some);
            }
            leaf = Some(self.leaf(bytes, header, entry).await?);
        }

        Err("PMTiles directories nested too deep".to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tile_ids_follow_the_levels_then_the_hilbert_curve() {
        assert_eq!(tile_id(0, 0, 0), Some(0));
        assert_eq!(
            [(0, 0), (0, 1), (1, 1), (1, 0)].map(|(x, y)| tile_id(1, x, y)),
            [1, 2, 3, 4].map(Some)
        );
        assert_eq!(tile_id(1, 2, 0), None);
        assert_eq!(tile_id(27, 0, 0), None);
    }

    #[test]
    fn an_entry_holds_its_run_or_the_leaf_its_id_falls_in() {
        let entry = |tile_id, run_length| Entry {
            tile_id,
            offset: 0,
            length: 1,
            run_length,
        };
        let entries = [entry(2, 2), entry(10, 0)];

        assert_eq!(find_entry(&entries, 1), None);
        assert_eq!(find_entry(&entries, 3), Some(entries[0]));
        assert_eq!(find_entry(&entries, 4), None);
        assert_eq!(find_entry(&entries, 1000), Some(entries[1]));
    }

    #[test]
    fn a_directory_whose_numbers_do_not_fit_is_an_error() {
        // Two entries, their ids 1 and u64::MAX further (a varint of ten bytes)
        let mut bytes = vec![2, 1];

        bytes.extend([0xff; 9]);
        bytes.push(1);
        bytes.extend([1; 6]);
        assert!(read_directory(&bytes).is_err());
    }

    #[test]
    fn a_header_is_read_from_its_fixed_places() {
        let mut bytes = vec![0; HEADER];

        bytes[..7].copy_from_slice(b"PMTiles");
        bytes[7] = 3;
        bytes[8..16].copy_from_slice(&127_u64.to_le_bytes());
        bytes[16..24].copy_from_slice(&40_u64.to_le_bytes());
        bytes[99..102].copy_from_slice(&[1, 2, 9]);
        bytes[102..106].copy_from_slice(&(-1_800_000_000_i32).to_le_bytes());
        bytes[118] = 4;

        let header = Header::read(&bytes).expect("a header");

        assert_eq!(header.root_directory, (127, 40));
        assert_eq!((header.tile_type, header.min_zoom, header.max_zoom), (1, 2, 9));
        assert_eq!(header.bounds[0], -180.0);
        assert_eq!(header.center[2], 4.0);
        assert!(Header::read(&bytes[..HEADER - 1]).is_err());
        bytes[7] = 2;
        assert!(Header::read(&bytes).is_err());
    }
}
