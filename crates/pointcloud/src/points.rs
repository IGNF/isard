//! The vertices of the points on the GPU, `STRIDE` bytes each, interleaved: x, y, z (f32, ECEF metres from the
//! node's anchor), red, green, blue and the class (u8), the intensity (u16), the return number and the number of
//! returns (u8). The 3D Tiles point clouds use the same vertices (class, intensity and returns 0).

use crate::frame::Grid;
use crate::las::{i32_at, u16_at};

/// Bytes per vertex
pub const STRIDE: usize = 20;
/// Offset in a vertex of the red, green, blue and class bytes
pub const COLOR: usize = 12;
/// Offset in a vertex of the intensity (u16)
pub const INTENSITY: usize = 16;
/// Offset in a vertex of the return number and the number of returns (u8 each)
pub const RETURNS: usize = 18;

/// What a vertex holds besides its position
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Attributes {
    /// Red, green, blue (8 bits each; white for formats without colors)
    pub rgb: [u8; 3],
    /// ASPRS classification (2 ground, 6 building…)
    pub class: u8,
    /// Return intensity, as stored
    pub intensity: u16,
    /// Return number, number of returns
    pub returns: [u8; 2],
}

/// Appends a vertex
pub fn push(out: &mut Vec<u8>, position: [f32; 3], a: &Attributes) {
    for v in position {
        out.extend(v.to_le_bytes());
    }
    out.extend(a.rgb);
    out.push(a.class);
    out.extend(a.intensity.to_le_bytes());
    out.extend(a.returns);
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
pub fn vertices(records: &[u8], layout: &Layout, grid: &Grid) -> Result<Vec<u8>, String> {
    let length = layout.record_length;

    if length < layout.minimum() || !records.len().is_multiple_of(length) {
        return Err("point records of a wrong size".into());
    }

    let count = records.len() / length;
    let colors = layout.rgb_offset();
    let rgb_at = |r: &[u8], i: usize| colors.and_then(|at| u16_at(r, at + 2 * i)).unwrap_or(0);
    let shift = if colors.is_some() && records.chunks(length).all(|r| (0..3).all(|i| rgb_at(r, i) <= 255)) {
        0
    } else {
        8
    };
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

#[cfg(test)]
mod tests;
