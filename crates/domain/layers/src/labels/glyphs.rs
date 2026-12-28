//! The glyph ranges of the labels read: `MapLibre`'s glyph format, 256 code points per protobuf file, each glyph a
//! signed distance field of `EM` px with a buffer of `BUFFER` px around it (its bitmap `width + 2 × BUFFER` by
//! `height + 2 × BUFFER` bytes). A code point given twice keeps its last glyph, as `MapLibre`'s glyph manager stores
//! them; the contract test reads two recorded ranges as `MapLibre` does (`tests/glyphs.rs`, `tests/fixtures/glyphs.json`).

use isard_graphic_engine::formats::protobuf::{Reader, Wire, zigzag};
use isard_graphic_engine::scene::text::{BUFFER, Placed};

/// The glyph files of a style without its own (`glyphs`): `OpenFreeMap`'s (written in the page's
/// `cartography/glyphs.ts` too)
pub const GLYPHS_URL: &str = "https://tiles.openfreemap.org/fonts/{fontstack}/{range}.pbf";

/// A glyph: its metrics (pixels at `EM`) and signed distances
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Glyph {
    /// Its code point
    pub id: u32,
    /// Its ink's width, without the buffer
    pub width: u32,
    /// Its ink's height, without the buffer
    pub height: u32,
    /// Its ink's offset right of the pen
    pub left: i32,
    /// Its ink's top above the baseline
    pub top: i32,
    /// How far the pen moves past it
    pub advance: u32,
    /// `(width + 2 × BUFFER) × (height + 2 × BUFFER)` signed distances, rows from the top; empty for a space
    pub bitmap: Vec<u8>,
}

/// The glyphs of a range file; one that cannot be read, or whose bitmap is not its size, is left out alone
///
/// # Errors
///
/// The file is malformed
pub fn read(bytes: &[u8]) -> Result<Vec<Glyph>, String> {
    let mut glyphs = Vec::new();
    let mut root = Reader::new(bytes);

    while let Some((number, value)) = root.field().map_err(|e| e.to_string())? {
        let (1, Wire::Bytes(stack)) = (number, value) else {
            continue;
        };
        let mut stack = Reader::new(stack);

        while let Some((number, value)) = stack.field().map_err(|e| e.to_string())? {
            if let (3, Wire::Bytes(glyph)) = (number, value) {
                glyphs.extend(read_glyph(glyph));
            }
        }
    }

    Ok(glyphs)
}

/// A glyph, None if it is malformed: a bitmap shorter or longer than its size would shift the bitmaps of the glyphs after
/// it. One without a bitmap (a space) has no ink, its advance alone moves the next ones, as in `MapLibre`
/// (`parseGlyphPbf`)
fn read_glyph(bytes: &[u8]) -> Option<Glyph> {
    let mut reader = Reader::new(bytes);
    let mut glyph = Glyph::default();
    let small = |v: u64| u32::try_from(v).ok();
    let signed = |v: u64| i32::try_from(zigzag(v)).ok();

    while let Some((number, value)) = reader.field().ok()? {
        match (number, value) {
            (1, Wire::Varint(v)) => glyph.id = small(v)?,
            (2, Wire::Bytes(b)) => glyph.bitmap = b.to_vec(),
            (3, Wire::Varint(v)) => glyph.width = small(v)?,
            (4, Wire::Varint(v)) => glyph.height = small(v)?,
            (5, Wire::Varint(v)) => glyph.left = signed(v)?,
            (6, Wire::Varint(v)) => glyph.top = signed(v)?,
            (7, Wire::Varint(v)) => glyph.advance = small(v)?,
            _ => {}
        }
    }

    if glyph.bitmap.is_empty() {
        (glyph.width, glyph.height) = (0, 0);
    }

    let side = |n: u32| u64::from(n) + 2 * u64::from(BUFFER);
    let expected = if glyph.width == 0 || glyph.height == 0 {
        0
    } else {
        side(glyph.width).checked_mul(side(glyph.height))?
    };

    // Without ink (a space), its advance alone counts
    if expected == 0 {
        glyph.bitmap.clear();
    }

    (glyph.bitmap.len() as u64 == expected).then_some(glyph)
}

impl Glyph {
    /// The glyph as a text is shaped with it, at `at` in the glyph page
    #[must_use]
    pub fn placed(&self, at: Option<(u32, u32)>) -> Placed {
        Placed {
            width: self.width,
            height: self.height,
            left: self.left,
            top: self.top,
            advance: self.advance,
            at,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A varint's bytes
    fn varint(mut v: u64) -> Vec<u8> {
        let mut out = Vec::new();

        loop {
            let byte = (v & 0x7f) as u8;

            v >>= 7;
            if v == 0 {
                out.push(byte);

                return out;
            }
            out.push(byte | 0x80);
        }
    }

    fn field(number: u32, wire: u64, payload: Vec<u8>) -> Vec<u8> {
        [varint(u64::from(number) << 3 | wire), payload].concat()
    }

    fn bytes(number: u32, b: &[u8]) -> Vec<u8> {
        field(number, 2, [varint(b.len() as u64), b.to_vec()].concat())
    }

    /// A glyph of `width` × `height` ink, its bitmap `bitmap` bytes long
    fn glyph(id: u32, (width, height): (u32, u32), bitmap: usize) -> Vec<u8> {
        [
            field(1, 0, varint(u64::from(id))),
            bytes(2, &vec![7; bitmap]),
            field(3, 0, varint(u64::from(width))),
            field(4, 0, varint(u64::from(height))),
            // left -1, top 15 (zigzag)
            field(5, 0, varint(1)),
            field(6, 0, varint(30)),
            field(7, 0, varint(12)),
        ]
        .concat()
    }

    /// A range file of one fontstack
    fn range(glyphs: &[Vec<u8>]) -> Vec<u8> {
        let stack = [
            vec![bytes(1, b"Noto Sans Regular")],
            glyphs.iter().map(|g| bytes(3, g)).collect(),
        ]
        .concat();

        bytes(1, &stack.concat())
    }

    #[test]
    fn reads_glyphs_with_their_metrics_and_bitmaps() {
        let glyphs = read(&range(&[glyph(65, (10, 16), 16 * 22), glyph(32, (0, 0), 0)])).expect("a range");

        assert_eq!(glyphs.len(), 2);
        assert_eq!(
            (
                glyphs[0].id,
                glyphs[0].width,
                glyphs[0].height,
                glyphs[0].left,
                glyphs[0].top,
                glyphs[0].advance
            ),
            (65, 10, 16, -1, 15, 12)
        );
        assert_eq!(glyphs[0].bitmap.len(), 16 * 22);
        assert_eq!(glyphs[1].bitmap, [0u8; 0]);
    }

    #[test]
    fn a_glyph_whose_bitmap_is_not_its_size_is_left_out_alone() {
        let read = read(&range(&[
            glyph(65, (10, 16), 100),
            glyph(66, (10, 16), 0),
            glyph(67, (u32::MAX, u32::MAX), 1),
            glyph(68, (10, 16), 16 * 22),
            glyph(32, (0, 16), 3),
        ]))
        .expect("a range");

        assert_eq!(read.iter().map(|g| g.id).collect::<Vec<_>>(), [66, 68, 32]);
        // Without a bitmap: no ink, its advance kept
        assert_eq!((read[0].width, read[0].height, read[0].advance), (0, 0, 12));
    }
}
