//! Domain · lidar — a node's points made into the vertices of the GPU, whatever the format stored them in; does not
//! know how they are fetched or drawn. A point file's records (their `Layout`) in the graphic engine's layout
//! (`isard_graphic_engine::renderer::meshes::vertices::points`), ECEF metres from the node's anchor; a COPC chunk, a
//! whole LAS or LAZ file (feature `laz`) and a Potree node decoded into them, as the decoding workers and the native
//! engine's threads decode them: one implementation for both.

use crate::lidar::frame::PositionGrid;
use crate::lidar::las::{i32_at, u16_at};
use isard_graphic_engine::renderer::meshes::vertices::points::{Attributes, STRIDE, push};

/// Points a node may hold: past it, refused before anything is allocated (COPC's writers make chunks of a few hundred
/// thousand points at most, Potree's converters fewer)
pub const MAX_POINTS: usize = 1 << 22;

/// The bits the colors of a node are shifted by to 8 bits: stored on 16, most files fill them, but some writers store
/// 8-bit values there. Told for the whole node (`narrow`: none of its values is past 255), for its points to keep their
/// colors relative to one another; a node of 16-bit colors all under 256, near black, is taken for one of 8 bits
pub(crate) const fn color_shift(narrow: bool) -> u32 {
    if narrow { 0 } else { 8 }
}

/// How the records of a file are laid out (its header)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    /// Point data record format: 0 to 3 (LAS 1.0 to 1.3, EPT's nodes often), 6 to 8 (LAS 1.4, COPC)
    pub format: u8,
    /// Bytes per record (at least its format's minimum, at most 1024)
    pub record_length: usize,
    /// x, y, z of a record = its integer × scale + offset
    pub scale: [f64; 3],
    /// x, y, z added to the scaled integers of a record (CRS units)
    pub offset: [f64; 3],
}

impl Layout {
    /// The layout in the numbers the worker gets: format, record length, scale, offset
    #[must_use]
    pub fn numbers(&self) -> [f64; 8] {
        let [sx, sy, sz] = self.scale;
        let [ox, oy, oz] = self.offset;

        [
            f64::from(self.format),
            self.record_length as f64,
            sx,
            sy,
            sz,
            ox,
            oy,
            oz,
        ]
    }

    /// The layout of `numbers` (`Layout::numbers`); an error unless they are 8 finite numbers of a format 0 to 3 or 6 to 8
    ///
    /// # Errors
    ///
    /// "bad point layout" unless `numbers` are 8 finite numbers, of a format 0 to 3 or 6 to 8 and a record length from
    /// the format's minimum to 1024
    pub fn parse(numbers: &[f64]) -> Result<Self, String> {
        let bad = || "bad point layout".to_owned();
        let [format, length, sx, sy, sz, ox, oy, oz] = numbers.try_into().map_err(|_| bad())?;
        let layout = Self {
            format: format as u8,
            record_length: length as usize,
            scale: [sx, sy, sz],
            offset: [ox, oy, oz],
        };

        if !((0.0..=3.0).contains(&format) || (6.0..=8.0).contains(&format))
            || format.fract() != 0.0
            || layout.record_length < layout.minimum()
            || length > 1024.0
        {
            return Err(bad());
        }
        if !numbers.iter().all(|v| v.is_finite()) {
            return Err(bad());
        }

        Ok(layout)
    }

    /// Bytes a record of its format holds at least (formats 0 to 3: 20, 28, 26, 34; 6 to 8: 30, 36, 38)
    fn minimum(&self) -> usize {
        match self.format {
            0 => 20,
            1 => 28,
            2 => 26,
            3 => 34,
            6 => 30,
            7 => 36,
            _ => 38,
        }
    }

    /// Whether its records hold colors (formats 2, 3, 7 and 8)
    #[must_use]
    pub fn has_colors(&self) -> bool {
        self.rgb_offset().is_some()
    }

    /// Where its records' colors are, None for a format without (0, 1, 6)
    fn rgb_offset(&self) -> Option<usize> {
        match self.format {
            2 => Some(20),
            3 => Some(28),
            7 | 8 => Some(30),
            _ => None,
        }
    }

    /// Whether its records are LAS 1.4's (formats 6 to 8): their class a byte of its own, their returns on 4 bits
    fn extended(&self) -> bool {
        self.format >= 6
    }
}

/// The vertices of the records of a chunk, positioned by the grid (its anchor their origin). Colors stored on 16 bits
/// are scaled to 8; a chunk whose colors all fit in 8 bits holds 8-bit colors (some writers store them so)
///
/// # Errors
///
/// Errors when the layout's record length is below its format's minimum or `records` is not a whole number
/// of records
pub fn vertices(records: &[u8], layout: &Layout, grid: &PositionGrid) -> Result<Vec<u8>, String> {
    let length = layout.record_length;

    if length < layout.minimum() || !records.len().is_multiple_of(length) {
        return Err("point records of a wrong size".into());
    }

    let count = records.len() / length;
    let colors = layout.rgb_offset();
    let rgb_at = |r: &[u8], i: usize| colors.and_then(|at| u16_at(r, at + 2 * i)).unwrap_or(0);
    let shift = color_shift(colors.is_none() || records.chunks(length).all(|r| (0..3).all(|i| rgb_at(r, i) <= 255)));
    let mut out = Vec::with_capacity(count * STRIDE);

    for r in records.chunks(length) {
        let [x, y, z] =
            [0, 1, 2].map(|i| f64::from(i32_at(r, i * 4).unwrap_or(0)) * layout.scale[i] + layout.offset[i]);
        let p = grid.point(x, y, z).as_vec3().to_array();
        let returns = r[14];
        let attributes = Attributes {
            rgb: if colors.is_some() {
                [0, 1, 2].map(|i| (rgb_at(r, i) >> shift) as u8)
            } else {
                [255; 3]
            },
            // LAS 1.4: the class a byte, the returns two nibbles; before: the class the low 5 bits of a byte, the
            // returns 3 bits each
            class: if layout.extended() { r[16] } else { r[15] & 0x1f },
            intensity: u16_at(r, 12).unwrap_or(0),
            returns: if layout.extended() {
                [returns & 0x0f, returns >> 4]
            } else {
                [returns & 0x07, (returns >> 3) & 0x07]
            },
        };

        push(&mut out, p, &attributes);
    }

    Ok(out)
}

/// The vertices of a COPC chunk of `count` points. `laz`: the data of the LAZ VLR; `layout`: format, record length,
/// scale and offset of the header; `grid`: the positions of the node's square
///
/// # Errors
///
/// A chunk the LAZ decoder cannot read, or of records shorter than the layout
#[cfg(any(feature = "laz", test))]
pub fn copc_vertices(
    chunk: &[u8],
    laz: &[u8],
    layout: &Layout,
    grid: &PositionGrid,
    count: u32,
) -> Result<Vec<u8>, String> {
    let records = crate::lidar::laz::decompress(chunk, laz, layout.record_length, count as usize)?;

    vertices(&records, layout, grid)
}

/// The vertices of a whole LAS or LAZ file (an EPT node, a Potree 1.x node), its layout read from its header
///
/// # Errors
///
/// A file that is neither, or that the LAZ decoder cannot read
#[cfg(any(feature = "laz", test))]
pub fn laz_file_vertices(file: &[u8], grid: &PositionGrid) -> Result<Vec<u8>, String> {
    let (layout, records) = crate::lidar::laz::decompress_file(file)?;

    vertices(&records, &layout, grid)
}

/// The vertices of a Potree node's `count` points, as its layout stores them, decompressed first when `BROTLI` (with
/// the feature `brotli`)
///
/// # Errors
///
/// A node shorter than its points, or BROTLI without the feature
pub fn potree_vertices(
    bytes: &[u8],
    layout: &crate::lidar::potree::Layout,
    grid: &PositionGrid,
    count: u32,
) -> Result<Vec<u8>, String> {
    let points = crate::lidar::potree::decode(bytes, layout, count as usize)?;
    let mut out = Vec::with_capacity(points.len() * STRIDE);

    for ([x, y, z], attributes) in &points {
        push(&mut out, grid.point(*x, *y, *z).as_vec3().to_array(), attributes);
    }

    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::DVec3;
    use isard_graphic_engine::renderer::meshes::vertices::points::{COLOR, INTENSITY, RETURNS};

    /// A grid where the CRS is ECEF itself around the origin: base = (x, y, 0), up = z
    fn identity() -> PositionGrid {
        let nodes = PositionGrid::nodes([0.0, 0.0], [100.0, 100.0], 2);

        PositionGrid {
            cubic: false,
            min: [0.0, 0.0],
            max: [100.0, 100.0],
            side: 2,
            vertical_scale: 1.0,
            base: nodes.iter().map(|&[x, y]| DVec3::new(x, y, 0.0)).collect(),
            up: vec![DVec3::Z; 4],
        }
    }

    fn record(format: u8, x: i32, rgb: [u16; 3]) -> Vec<u8> {
        let mut r = vec![0u8; [30, 36, 38][usize::from(format - 6)]];

        r[0..4].copy_from_slice(&x.to_le_bytes());
        r[4..8].copy_from_slice(&200i32.to_le_bytes());
        r[8..12].copy_from_slice(&(-50i32).to_le_bytes());
        r[12..14].copy_from_slice(&999u16.to_le_bytes());
        r[14] = 0x32;
        r[16] = 6;
        if format >= 7 {
            for (i, c) in rgb.iter().enumerate() {
                r[30 + 2 * i..32 + 2 * i].copy_from_slice(&c.to_le_bytes());
            }
        }

        r
    }

    fn layout(format: u8) -> Layout {
        Layout {
            format,
            record_length: [30, 36, 38][usize::from(format - 6)],
            scale: [0.1; 3],
            offset: [10.0, 0.0, 5.0],
        }
    }

    #[test]
    fn records_become_vertices() {
        let records = [record(7, 100, [65535, 32768, 0]), record(7, 300, [256, 0, 0])].concat();
        let v = vertices(&records, &layout(7), &identity()).unwrap();

        assert_eq!(v.len(), 2 * STRIDE);

        let f = |at: usize| f32::from_le_bytes(v[at..at + 4].try_into().unwrap());

        // x = 100 × 0.1 + 10, y = 20, z = -5 + 5
        assert_eq!([f(0), f(4), f(8)], [20.0, 20.0, 0.0]);
        assert_eq!(&v[COLOR..COLOR + 4], &[255, 128, 0, 6]);
        assert_eq!(u16::from_le_bytes([v[INTENSITY], v[INTENSITY + 1]]), 999);
        assert_eq!(&v[RETURNS..RETURNS + 2], &[2, 3]);
        assert_eq!(f(STRIDE), 40.0);
    }

    #[test]
    fn colors_on_8_bits_are_kept() {
        let records = [record(8, 0, [200, 100, 50]), record(8, 1, [255, 0, 0])].concat();
        let v = vertices(&records, &layout(8), &identity()).unwrap();

        assert_eq!(&v[COLOR..COLOR + 3], &[200, 100, 50]);

        // Without colors: white
        let v = vertices(&record(6, 0, [0; 3]), &layout(6), &identity()).unwrap();

        assert_eq!(&v[COLOR..COLOR + 4], &[255, 255, 255, 6]);
    }

    #[test]
    fn layouts_are_checked() {
        let l = layout(7);

        assert_eq!(Layout::parse(&l.numbers()).unwrap(), l);
        assert!(Layout::parse(&[5.0, 30.0, 1.0, 1.0, 1.0, 0.0, 0.0, 0.0]).is_err());
        assert!(Layout::parse(&[7.0, 30.0, 1.0, 1.0, 1.0, 0.0, 0.0, 0.0]).is_err());
        assert!(Layout::parse(&[7.0, 36.0, f64::NAN, 1.0, 1.0, 0.0, 0.0, 0.0]).is_err());
        assert!(Layout::parse(&[7.0, 36.0]).is_err());
        assert!(vertices(&[0; 31], &layout(6), &identity()).is_err());
    }
}
