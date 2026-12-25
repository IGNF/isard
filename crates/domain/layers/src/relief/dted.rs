//! DTED (Digital Terrain Elevation Data, MIL-PRF-89020), levels 0 to 2: a cell of a degree, its header (UHL: its
//! origin, its posts' intervals and counts), then a record per meridian from west to east, each post from south to
//! north, a big-endian signed-magnitude 16-bit height in metres above the geoid (EGM96), -32767 where it has none.
//! Read whole: a cell is some 3 MB at level 1 (3″), 25 MB at level 2 (1″). The relief's tiles are sampled from it.

use glam::DVec2;
use isard_geodesy::crs::lon_lat;
use isard_map::camera::tiles::TileId;
use isard_map::ground::kept::SIDE;
use std::fmt;

/// A cell read: its south-west corner, its posts' spacing (degrees), their counts, their heights
#[derive(Clone, Debug, PartialEq)]
pub struct Cell {
    /// South-west corner (degrees)
    pub west: f64,
    /// South-west corner (degrees)
    pub south: f64,
    /// Degrees between meridians, between parallels
    pub lon_interval: f64,
    /// Degrees between posts on a meridian
    pub lat_interval: f64,
    /// Meridians (columns, west to east) and posts on each (south to north)
    pub columns: usize,
    /// Posts on each meridian
    pub rows: usize,
    /// Metres, `heights[column * rows + row]`, NaN where the cell has none
    pub heights: Vec<f32>,
}

/// Why bytes are not a DTED cell
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotACell {
    /// They do not start with a UHL record
    NoUhl,
    /// Its header gives no grid of posts
    NoGrid,
    /// The file ends before its last record
    CutShort,
    /// A record does not open with its sentinel
    NoSentinel(usize),
}

impl fmt::Display for NotACell {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoUhl => f.write_str("not a DTED file (no UHL record)"),
            Self::NoGrid => f.write_str("a DTED header without its grid"),
            Self::CutShort => f.write_str("a DTED file cut short"),
            Self::NoSentinel(record) => write!(f, "DTED record {record} without its sentinel"),
        }
    }
}

impl std::error::Error for NotACell {}

/// The bytes before the first record: UHL, DSI and ACC
const HEADER: usize = 80 + 648 + 2700;
/// A record's bytes before and after its posts: its sentinel and counts, its checksum
const RECORD_HEAD: usize = 8;
const RECORD_TAIL: usize = 4;
/// The sentinel opening each record
const SENTINEL: u8 = 0xaa;
/// No height (signed magnitude: -32767)
const VOID: u16 = 0xffff;

/// A number written in ASCII in the header, 0 for blanks; NaN for anything else
fn number(bytes: &[u8], from: usize, length: usize) -> f64 {
    let text = bytes
        .get(from..from + length)
        .map_or("", |b| std::str::from_utf8(b).unwrap_or("?"));
    let text = text.trim();

    if text.is_empty() {
        0.0
    } else {
        text.parse().unwrap_or(f64::NAN)
    }
}

/// Degrees of a `DDDMMSSH` field at `from`: south and west negative
fn degrees(bytes: &[u8], from: usize) -> f64 {
    let hemisphere = bytes.get(from + 7).copied().unwrap_or(b' ').to_ascii_uppercase();
    let sign = if hemisphere == b'S' || hemisphere == b'W' {
        -1.0
    } else {
        1.0
    };

    sign * (number(bytes, from, 3) + number(bytes, from + 3, 2) / 60.0 + number(bytes, from + 5, 2) / 3600.0)
}

/// Reads a DTED cell
///
/// # Errors
///
/// The bytes are not one (`NotACell`)
pub fn parse(bytes: &[u8]) -> Result<Cell, NotACell> {
    if !bytes.starts_with(b"UHL") {
        return Err(NotACell::NoUhl);
    }

    let (west, south) = (degrees(bytes, 4), degrees(bytes, 12));
    // Tenths of a second
    let (lon_interval, lat_interval) = (number(bytes, 20, 4) / 36_000.0, number(bytes, 24, 4) / 36_000.0);
    let (columns, rows) = (number(bytes, 47, 4), number(bytes, 51, 4));

    if ![west, south, lon_interval, lat_interval, columns, rows]
        .iter()
        .all(|v| v.is_finite())
        || columns < 2.0
        || rows < 2.0
    {
        return Err(NotACell::NoGrid);
    }

    let (columns, rows) = (columns as usize, rows as usize);
    let record = RECORD_HEAD + 2 * rows + RECORD_TAIL;

    if bytes.len() < HEADER + columns * record {
        return Err(NotACell::CutShort);
    }

    let mut heights = Vec::with_capacity(columns * rows);

    for column in 0..columns {
        let start = HEADER + column * record;

        if bytes[start] != SENTINEL {
            return Err(NotACell::NoSentinel(column));
        }

        let posts = &bytes[start + RECORD_HEAD..start + RECORD_HEAD + 2 * rows];

        heights.extend(
            posts
                .as_chunks::<2>()
                .0
                .iter()
                .map(|&post| match u16::from_be_bytes(post) {
                    VOID => f32::NAN,
                    // A signed magnitude: its high bit the sign
                    raw if raw & 0x8000 != 0 => -f32::from(raw & 0x7fff),
                    raw => f32::from(raw),
                }),
        );
    }

    Ok(Cell {
        west,
        south,
        lon_interval,
        lat_interval,
        columns,
        rows,
        heights,
    })
}

impl Cell {
    /// Its height at a point, bilinear between its posts; NaN off the cell or where a post has none
    #[must_use]
    pub fn height(&self, lon: f64, lat: f64) -> f64 {
        let x = (lon - self.west) / self.lon_interval;
        let y = (lat - self.south) / self.lat_interval;
        let (last_column, last_row) = ((self.columns - 1) as f64, (self.rows - 1) as f64);

        if !(x >= 0.0 && y >= 0.0 && x <= last_column && y <= last_row) {
            return f64::NAN;
        }

        let column = (x.floor() as usize).min(self.columns - 2);
        let row = (y.floor() as usize).min(self.rows - 2);
        let (tx, ty) = (x - column as f64, y - row as f64);
        let at = |i: usize, j: usize| f64::from(self.heights[(column + i) * self.rows + row + j]);

        (at(0, 0) * (1.0 - tx) + at(1, 0) * tx) * (1.0 - ty) + (at(0, 1) * (1.0 - tx) + at(1, 1) * tx) * ty
    }

    /// The altitudes of a relief tile, sampled at its pixels' centers, NaN off the cell; None where the cell is not
    #[must_use]
    pub fn tile(&self, tile: TileId) -> Option<Vec<f32>> {
        let n = f64::from(1u32 << tile.z);
        let (x, y) = (f64::from(tile.x), f64::from(tile.y));
        let north_west = lon_lat(DVec2::new(x / n, y / n));
        let south_east = lon_lat(DVec2::new((x + 1.0) / n, (y + 1.0) / n));
        let east = self.west + (self.columns - 1) as f64 * self.lon_interval;
        let north = self.south + (self.rows - 1) as f64 * self.lat_interval;

        if south_east.x <= self.west || north_west.x >= east || north_west.y <= self.south || south_east.y >= north {
            return None;
        }

        let center = |i: usize| (i as f64 + 0.5) / SIDE as f64;
        let longitudes: Vec<f64> = (0..SIDE)
            .map(|column| lon_lat(DVec2::new((x + center(column)) / n, 0.5)).x)
            .collect();
        let mut out = Vec::with_capacity(SIDE * SIDE);

        for row in 0..SIDE {
            let lat = lon_lat(DVec2::new(0.0, (y + center(row)) / n)).y;

            out.extend(longitudes.iter().map(|&lon| self.height(lon, lat) as f32));
        }

        Some(out)
    }
}

/// Whether a URL is a DTED cell's: `.dt0`, `.dt1`, `.dt2`
#[must_use]
pub fn is_dted(url: &str) -> bool {
    level(url).is_some()
}

/// The finest level worth drawing a cell at (its posts some 1 km, 90 m and 30 m apart): finer, its tiles of that level
/// are interpolated. The first `.dt0` to `.dt2` of the URL says its level, 13 for none
#[must_use]
pub fn max_level(url: &str) -> u8 {
    let lower = url.to_ascii_lowercase();
    let level = lower
        .match_indices(".dt")
        .find_map(|(at, _)| lower.as_bytes().get(at + 3).filter(|d| (b'0'..=b'2').contains(d)));

    match level {
        Some(b'0') => 8,
        Some(b'1') => 11,
        _ => 13,
    }
}

/// The DTED level a URL ends with (`.dt0` to `.dt2`, before its query or fragment), as its ASCII digit
fn level(url: &str) -> Option<u8> {
    let path = url.split(['?', '#']).next().unwrap_or(url).as_bytes();
    let [.., dot, d, t, digit] = path else {
        return None;
    };

    (*dot == b'.' && d.eq_ignore_ascii_case(&b'd') && t.eq_ignore_ascii_case(&b't') && (b'0'..=b'2').contains(digit))
        .then_some(*digit)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_url_says_its_level() {
        assert!(is_dted("https://e.fr/n45.DT1?x=1"));
        assert!(!is_dted("https://e.fr/n45.dt3"));
        assert_eq!(["a.dt0", "a.dt1#f", "a.dt2", "a.tif"].map(max_level), [8, 11, 13, 13]);
    }
}
