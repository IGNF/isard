//! A tile of raw altitudes: 256 × 256 little-endian floats (`image/x-bil;bits=32`, a WMS `GetMap`), maybe followed by
//! the validity mask an `ArcGIS` image service appends (`format=bsq`, `altitudes::apply_mask`). The one reading of such
//! a grid, in the browser and natively.

use super::altitudes::apply_mask;
use isard_map::ground::kept::SIDE;
use std::fmt;

/// Bytes of a grid's floats, and of the mask that may follow them
const GRID_BYTES: usize = SIDE * SIDE * 4;
const MASK_BYTES: usize = SIDE * SIDE / 8;

/// A body that is no grid of altitudes: a server error may come as a 200 with an XML exception
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotAGrid {
    /// Its length in bytes
    pub bytes: usize,
}

impl fmt::Display for NotAGrid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} bytes, not a grid of {SIDE} × {SIDE} floats", self.bytes)
    }
}

impl std::error::Error for NotAGrid {}

/// The altitudes of a grid's bytes, rows from the north; the pixels its mask marks invalid NaN
///
/// # Errors
///
/// The body is neither a grid nor a grid and its mask
pub fn read(bytes: &[u8]) -> Result<Vec<f32>, NotAGrid> {
    if bytes.len() != GRID_BYTES && bytes.len() != GRID_BYTES + MASK_BYTES {
        return Err(NotAGrid { bytes: bytes.len() });
    }

    let (grid, mask) = bytes.split_at(GRID_BYTES);
    let mut heights: Vec<f32> = grid.as_chunks::<4>().0.iter().map(|&b| f32::from_le_bytes(b)).collect();

    if !mask.is_empty() {
        apply_mask(&mut heights, mask);
    }

    Ok(heights)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_grid_its_mask_and_a_body_that_is_neither() {
        let mut bytes: Vec<u8> = (0..SIDE * SIDE).flat_map(|i| (i as f32).to_le_bytes()).collect();

        assert_eq!(read(&bytes).map(|h| (h[0], h[SIDE * SIDE - 1])), Ok((0.0, 65535.0)));

        // The second pixel invalid, the others valid
        let mut mask = vec![0xff; MASK_BYTES];

        mask[0] = 0b1011_1111;
        bytes.extend(mask);

        let heights = read(&bytes).expect("a grid and its mask");

        assert!(heights[1].is_nan() && heights[0].to_bits() == 0 && heights[2].to_bits() == 2f32.to_bits());
        assert_eq!(read(b"<ExceptionReport/>"), Err(NotAGrid { bytes: 18 }));
    }
}
