//! Domain · lidar — COPC read: the info VLR (the octree's cube, the root spacing, the root hierarchy page) and the
//! hierarchy pages; does not know how the octree is traversed or drawn. A page lists nodes by key (depth, x, y, z) with
//! the place of their LAZ chunk in the file and their point count; a count of -1 points to a page of its own, read once
//! the traversal reaches it, as implicit tiling grows a 3D Tiles tree.

use crate::lidar::las::{Header, f64_at, i32_at, u32_at, u64_at};

/// The COPC info VLR (user `copc`, record 1)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Info {
    /// Center of the octree's cube (CRS units)
    pub center: [f64; 3],
    /// Half the side of the octree's cube (CRS units)
    pub halfsize: f64,
    /// Distance between the points of the root node (CRS units), halved at each level
    pub spacing: f64,
    /// Where the root hierarchy page is
    pub root_page: Page,
}

/// Where a hierarchy page is in the file
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Page {
    /// Byte offset in the file
    pub offset: u64,
    /// Bytes (at most `MAX_PAGE` to be fetched)
    pub size: u64,
}

/// The head of a COPC file: its header, the COPC info, the LAZ items, the CRS
#[derive(Clone, Debug, PartialEq)]
pub struct Copc {
    /// The LAS 1.4 header (point format 6 to 8)
    pub header: Header,
    /// The COPC info VLR
    pub info: Info,
    /// Data of the LAZ VLR (user `laszip encoded`, record 22204): how the chunks are compressed
    pub laz: Vec<u8>,
    /// The WKT of the CRS (user `LASF_Projection`, record 2112), if the VLRs hold it
    pub wkt: Option<String>,
}

/// Bytes a page may hold (32 bytes per entry: 128 Ki entries); a larger one is refused, and said, before it is fetched.
/// The format sets no limit: this one keeps a damaged size from downloading the whole file
pub const MAX_PAGE: u64 = 4 << 20;
/// Deepest level read: 2^20 nodes along an axis, far past any file
pub const MAX_DEPTH: u32 = 20;

/// What `Copc::parse` found in the first bytes of a file
#[derive(Debug, PartialEq)]
pub enum Head {
    /// The head is complete
    Ready(Box<Copc>),
    /// The VLRs run past the bytes given: the first `n` bytes are needed
    More(usize),
}

impl Copc {
    /// Reads the head of a COPC file from its first bytes: the header and the VLRs, which end at
    /// `point_data_offset` (`Head::More` when the bytes stop before)
    ///
    /// # Errors
    ///
    /// Errors on a malformed LAS header (see `Header::parse`), a point format other than 6 to 8, a
    /// truncated VLR, no COPC info VLR (not a COPC file), a truncated or bad COPC info (center, halfsize, spacing not
    /// finite, or not positive) or no LAZ VLR
    pub fn parse(bytes: &[u8]) -> Result<Head, String> {
        let header = Header::parse(bytes)?;

        if !(6..=8).contains(&header.point_format) {
            return Err(format!(
                "point format {}: COPC holds formats 6 to 8",
                header.point_format
            ));
        }

        let end = header.point_data_offset as usize;

        if bytes.len() < end {
            return Ok(Head::More(end));
        }

        let vlrs = header.vlrs(bytes)?;
        let find = |user: &str, record: u16| vlrs.iter().find(|v| v.user == user && v.record == record);
        let info = find("copc", 1).ok_or("no COPC info VLR: not a COPC file")?;
        let data = info.data;
        let truncated = || "truncated COPC info".to_owned();
        let [cx, cy, cz, halfsize, spacing] = [0, 8, 16, 24, 32].map(|at| f64_at(data, at).unwrap_or(f64::NAN));
        let root_page = Page {
            offset: u64_at(data, 40).ok_or_else(truncated)?,
            size: u64_at(data, 48).ok_or_else(truncated)?,
        };

        if ![cx, cy, cz, halfsize, spacing].iter().all(|v| v.is_finite()) || halfsize <= 0.0 || spacing <= 0.0 {
            return Err("bad COPC info".into());
        }

        let laz = find("laszip encoded", 22204).ok_or("no LAZ VLR")?;
        let wkt = find("LASF_Projection", 2112).map(|v| crate::lidar::las::text(v.data));

        Ok(Head::Ready(Box::new(Self {
            header,
            info: Info {
                center: [cx, cy, cz],
                halfsize,
                spacing,
                root_page,
            },
            laz: laz.data.to_vec(),
            wkt: wkt.filter(|w| !w.is_empty()),
        })))
    }
}

/// A node of the octree: its depth and position along each axis at that depth (0 to 2^depth - 1)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Key {
    /// Level in the octree, 0 at the root
    pub depth: u32,
    /// Position along x at that depth
    pub x: u32,
    /// Position along y at that depth
    pub y: u32,
    /// Position along z at that depth
    pub z: u32,
}

impl Key {
    /// The root node: depth 0, the whole cube
    pub const ROOT: Self = Self {
        depth: 0,
        x: 0,
        y: 0,
        z: 0,
    };

    /// The node one level up, None for the root
    #[must_use]
    pub fn parent(&self) -> Option<Self> {
        (self.depth > 0).then(|| Self {
            depth: self.depth - 1,
            x: self.x >> 1,
            y: self.y >> 1,
            z: self.z >> 1,
        })
    }

    /// Its child `child`, numbered as Potree does (x the bit 4, y 2, z 1); None past `MAX_DEPTH`
    #[must_use]
    pub fn child(&self, child: u32) -> Option<Self> {
        (self.depth < MAX_DEPTH).then(|| Self {
            depth: self.depth + 1,
            x: 2 * self.x + ((child >> 2) & 1),
            y: 2 * self.y + ((child >> 1) & 1),
            z: 2 * self.z + (child & 1),
        })
    }

    /// Whether it is a node an octree may have: at `MAX_DEPTH` at most, its position within its level
    #[must_use]
    pub fn in_octree(&self) -> bool {
        self.depth <= MAX_DEPTH && [self.x, self.y, self.z].iter().all(|&v| v >> self.depth == 0)
    }

    /// Whether `self` is `other` or below it
    #[must_use]
    pub fn within(&self, other: &Self) -> bool {
        let Some(shift) = self.depth.checked_sub(other.depth) else {
            return false;
        };

        (self.x >> shift, self.y >> shift, self.z >> shift) == (other.x, other.y, other.z)
    }

    /// Its cube in the octree of `info`: minimum corner and side (CRS units)
    #[must_use]
    pub fn cube(&self, info: &Info) -> ([f64; 3], f64) {
        let side = 2.0 * info.halfsize / f64::from(1u32 << self.depth.min(31));
        let index = [self.x, self.y, self.z];
        let min = [0, 1, 2].map(|i| info.center[i] - info.halfsize + f64::from(index[i]) * side);

        (min, side)
    }
}

/// An entry of a hierarchy page
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    /// The node it describes
    pub key: Key,
    /// Where its chunk is in the file (or its page, `count` -1)
    pub offset: u64,
    /// Bytes of its chunk (or of its page)
    pub size: u32,
    /// Points of its chunk; -1: the entry is a page
    pub count: i32,
}

/// Bytes of an entry
const ENTRY: usize = 32;

/// The entries of a hierarchy page; a malformed entry (a key out of its level, a negative size) is an error
///
/// # Errors
///
/// Errors when `bytes` is not a whole number of 32-byte entries, or on an entry with a negative key, a key
/// out of its level (or deeper than `MAX_DEPTH`), a negative size or a count below -1
pub fn parse_page(bytes: &[u8]) -> Result<Vec<Entry>, String> {
    if !bytes.len().is_multiple_of(ENTRY) {
        return Err("hierarchy page of a wrong size".into());
    }

    bytes
        .as_chunks::<ENTRY>()
        .0
        .iter()
        .map(|e| {
            let at = |i| i32_at(e, i).unwrap_or(-1);
            let (depth, x, y, z) = (at(0), at(4), at(8), at(12));
            let (Ok(depth), Ok(x), Ok(y), Ok(z)) = (
                u32::try_from(depth),
                u32::try_from(x),
                u32::try_from(y),
                u32::try_from(z),
            ) else {
                return Err("negative key in a hierarchy page".to_owned());
            };

            let key = Key { depth, x, y, z };

            if !key.in_octree() {
                return Err("key out of its level in a hierarchy page".into());
            }

            let size = i32_at(e, 24).unwrap_or(-1);
            let count = i32_at(e, 28).unwrap_or(-2);

            if size < 0 || count < -1 {
                return Err("bad entry in a hierarchy page".into());
            }

            Ok(Entry {
                key,
                offset: u64_at(e, 16).unwrap_or(0),
                size: u32_at(e, 24).unwrap_or(0),
                count,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const PARIS: &[u8] = include_bytes!("../../data/lidar/paris_header.bin");
    const PARIS_PAGE: &[u8] = include_bytes!("../../data/lidar/paris_page.bin");
    const AUTZEN: &[u8] = include_bytes!("../../data/lidar/autzen_header.bin");

    fn paris() -> Copc {
        match Copc::parse(PARIS).unwrap() {
            Head::Ready(copc) => *copc,
            Head::More(_) => panic!("the whole head is there"),
        }
    }

    #[test]
    fn reads_the_head_of_a_lidar_hd_tile() {
        let copc = paris();

        assert_eq!(copc.info.center, [652_500.0, 6_861_500.0, 522.21]);
        assert_eq!(copc.info.halfsize, 500.0);
        assert!((copc.info.spacing - 6.802_721).abs() < 1e-6);
        assert_eq!(
            copc.info.root_page,
            Page {
                offset: 102_014_894,
                size: 12_832
            }
        );
        assert_eq!(copc.laz.len(), 40);
        assert!(copc.wkt.as_deref().unwrap().contains("Lambert-93"));
        // Cut before the end of the VLRs: the bytes needed
        assert_eq!(Copc::parse(&PARIS[..600]).unwrap(), Head::More(1418));
    }

    #[test]
    fn reads_the_head_of_autzen_with_its_colors() {
        let Head::Ready(copc) = Copc::parse(AUTZEN).unwrap() else {
            panic!("the whole head is there");
        };

        assert_eq!((copc.header.point_format, copc.header.record_length), (7, 36));
        assert!(copc.wkt.as_deref().unwrap().contains("Oregon GIC Lambert (ft)"));
    }

    #[test]
    fn reads_the_root_page() {
        let entries = parse_page(PARIS_PAGE).unwrap();

        assert_eq!(entries.len(), 401);

        let root = entries.iter().find(|e| e.key == Key::ROOT).unwrap();

        assert_eq!((root.offset, root.size, root.count), (101_315_967, 697_096, 62_403));
        assert!(entries.iter().all(|e| e.count > 0 && e.key.depth <= 5));

        // Every point of the file in a node of the page
        let total: u64 = entries.iter().map(|e| u64::from(e.count.unsigned_abs())).sum();

        assert_eq!(total, paris().header.point_count);
    }

    #[test]
    fn cubes_halve_at_each_level() {
        let info = paris().info;
        let close = |(a, s): ([f64; 3], f64), (b, t): ([f64; 3], f64)| {
            (s - t).abs() < 1e-9 && a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-9)
        };

        assert!(close(Key::ROOT.cube(&info), ([652_000.0, 6_861_000.0, 22.21], 1000.0)));

        let k = Key {
            depth: 2,
            x: 3,
            y: 1,
            z: 0,
        };

        assert!(close(k.cube(&info), ([652_750.0, 6_861_250.0, 22.21], 250.0)));
        assert!(k.within(&Key::ROOT) && k.within(&k) && !Key::ROOT.within(&k));
        assert_eq!(k.parent().unwrap().parent(), Some(Key::ROOT));
    }

    #[test]
    fn malformed_pages_are_errors() {
        assert!(parse_page(&PARIS_PAGE[..33]).is_err());

        let mut bad = PARIS_PAGE[..64].to_vec();

        // x past its level
        bad[4..8].copy_from_slice(&5i32.to_le_bytes());
        bad[0..4].copy_from_slice(&1i32.to_le_bytes());
        assert!(parse_page(&bad).is_err());

        let mut bad = PARIS_PAGE[..64].to_vec();

        bad[0..4].copy_from_slice(&(-1i32).to_le_bytes());
        assert!(parse_page(&bad).is_err());

        let mut bad = PARIS_PAGE[..64].to_vec();

        bad[28..32].copy_from_slice(&(-7i32).to_le_bytes());
        assert!(parse_page(&bad).is_err());
    }
}
