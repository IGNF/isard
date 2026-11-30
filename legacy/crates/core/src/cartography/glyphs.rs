//! The glyph ranges of the labels read: `MapLibre`'s glyph format, 256 code points per protobuf file, each glyph a
//! signed distance field of 24 px with a buffer of 3 px around it (its bitmap `(width + 6) × (height + 6)` bytes), and
//! a label's text shaped with them into the symbol layer's quads, as a native application reads and shapes them (the
//! browser's SDK does both in `cartography/glyphs.ts`).

use super::symbols::QUAD_FLOATS;
use glam::DVec2;
use isard_graphic_engine::formats::protobuf::{Reader, Wire, zigzag};

/// Size the glyphs are drawn at in the files (pixels)
pub const EM: f64 = 24.0;
/// The buffer round each glyph's ink in its bitmap (pixels)
pub const BUFFER: u32 = 3;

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

/// The glyphs of a range file
///
/// # Errors
///
/// The file is malformed, or a glyph's bitmap is not its size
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
                glyphs.push(read_glyph(glyph)?);
            }
        }
    }

    Ok(glyphs)
}

fn read_glyph(bytes: &[u8]) -> Result<Glyph, String> {
    let mut reader = Reader::new(bytes);
    let mut glyph = Glyph::default();
    let small = |v: u64| u32::try_from(v).map_err(|_| "glyphs: a metric past u32".to_owned());
    let signed = |v: u64| i32::try_from(zigzag(v)).map_err(|_| "glyphs: an offset past i32".to_owned());

    while let Some((number, value)) = reader.field().map_err(|e| e.to_string())? {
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

    let side = |n: u32| u64::from(n) + 2 * u64::from(BUFFER);
    let expected = if glyph.width == 0 || glyph.height == 0 {
        0
    } else {
        side(glyph.width) * side(glyph.height)
    };

    if !glyph.bitmap.is_empty() && glyph.bitmap.len() as u64 != expected {
        return Err(format!("glyphs: glyph {}'s bitmap is not its size", glyph.id));
    }

    Ok(glyph)
}

/// A glyph as a text is shaped with it: its metrics (pixels at `EM`) and its place in the glyph page (texels, its
/// buffer included), None for a glyph without ink or that did not fit
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Placed {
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
    /// The top left corner of its bitmap in the glyph page
    pub at: Option<(u32, u32)>,
}

impl Placed {
    /// A glyph read, at `at` in the glyph page
    #[must_use]
    pub fn of(glyph: &Glyph, at: Option<(u32, u32)>) -> Self {
        Self {
            width: glyph.width,
            height: glyph.height,
            left: glyph.left,
            top: glyph.top,
            advance: glyph.advance,
            at,
        }
    }
}

/// How a label's text is laid out (`MapLibre`'s `text-size`, `text-max-width`, `text-line-height`, `text-anchor`)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextLayout {
    /// The text's size (CSS pixels)
    pub size: f64,
    /// Past this width (ems) a line wraps at its last space
    pub max_width: f64,
    /// From one baseline to the next (ems)
    pub line_height: f64,
    /// The text above its anchor (`bottom`), else centered on it
    pub above: bool,
}

/// A text shaped: its glyphs' quads (`QUAD_FLOATS` each: the label 0, to be set, and no turn) and its ink's box, CSS
/// pixels from the anchor
#[derive(Clone, Debug, PartialEq)]
pub struct Shaped {
    /// One quad per glyph with ink
    pub quads: Vec<[f32; QUAD_FLOATS]>,
    /// Its ink's box: left, top, right, bottom
    pub bounds: [f32; 4],
}

/// A text's glyphs on their lines (wrapped greedily at spaces past `max_width`, each line centered), placed around the
/// anchor by their ink's box: above it or centered on it. `glyph` gives a character's glyph, None for one without (a
/// space then moves the pen by a quarter of an em). None if no glyph has ink
#[must_use]
pub fn shape(text: &str, glyph: impl Fn(char) -> Option<Placed>, layout: &TextLayout) -> Option<Shaped> {
    let k = layout.size / EM;
    let advance = |&(c, g): &(char, Option<Placed>)| {
        g.map_or(if c.is_whitespace() { EM / 4.0 } else { 0.0 }, |g| f64::from(g.advance))
    };
    let limit = layout.max_width * EM;
    let mut lines: Vec<Vec<(char, Option<Placed>)>> = Vec::new();
    let mut line = Vec::new();
    let (mut width, mut last_space) = (0.0, None);

    for c in text.chars().map(|c| (c, glyph(c))) {
        width += advance(&c);
        if c.0.is_whitespace() {
            last_space = Some(line.len());
        }
        line.push(c);
        if width > limit
            && let Some(space) = last_space.filter(|&s| s > 0)
        {
            let rest = line.split_off(space + 1);

            line.pop();
            lines.push(std::mem::replace(&mut line, rest));
            width = line.iter().map(advance).sum();
            last_space = None;
        }
    }
    lines.push(line);

    let buffer = f64::from(BUFFER);
    let mut quads = Vec::new();
    let (mut lo, mut hi) = (DVec2::INFINITY, DVec2::NEG_INFINITY);

    for (i, line) in lines.iter().enumerate() {
        let baseline = i as f64 * layout.line_height * EM;
        let mut pen = -line.iter().map(advance).sum::<f64>() / 2.0;

        for c in line {
            if let Some(g) = c.1
                && let Some((u, v)) = g.at
            {
                let size = DVec2::new(f64::from(g.width), f64::from(g.height)) + 2.0 * buffer;
                let corner = DVec2::new(pen + f64::from(g.left) - buffer, baseline - f64::from(g.top) - buffer);
                let uv = DVec2::new(f64::from(u), f64::from(v));

                quads.push((corner, size, uv));
                lo = lo.min(corner + buffer);
                hi = hi.max(corner + size - buffer);
            }
            pen += advance(c);
        }
    }
    if quads.is_empty() {
        return None;
    }

    // Above the anchor, or centered on it
    let shift = DVec2::new(
        -(lo.x + hi.x) / 2.0,
        if layout.above { -hi.y } else { -(lo.y + hi.y) / 2.0 },
    );
    let (lo, hi) = ((lo + shift) * k, (hi + shift) * k);

    Some(Shaped {
        quads: quads
            .into_iter()
            .map(|(corner, texels, uv)| {
                // The box at the text's size, its place in the page in texels at `EM`
                let (at, size, end) = ((corner + shift) * k, texels * k, uv + texels);

                [
                    0.0,
                    at.x as f32,
                    at.y as f32,
                    size.x as f32,
                    size.y as f32,
                    uv.x as f32,
                    uv.y as f32,
                    end.x as f32,
                    end.y as f32,
                    k as f32,
                    0.0,
                ]
            })
            .collect(),
        bounds: [lo.x as f32, lo.y as f32, hi.x as f32, hi.y as f32],
    })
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
    fn a_bitmap_not_its_size_is_an_error() {
        assert!(read(&range(&[glyph(65, (10, 16), 100)])).is_err());
    }

    /// A glyph of 10 × 10 ink and an advance of 12 at (0, 0) in the page, its ink 10 above the baseline
    fn letter(c: char) -> Option<Placed> {
        (!c.is_whitespace()).then_some(Placed {
            width: 10,
            height: 10,
            left: 0,
            top: 10,
            advance: 12,
            at: Some((0, 0)),
        })
    }

    const LAYOUT: TextLayout = TextLayout {
        size: EM,
        max_width: 1.0,
        line_height: 1.2,
        above: false,
    };

    #[test]
    fn a_text_wraps_at_its_spaces_past_its_width() {
        // "ab cd" is 54 px across, over an em of 24: two lines of two glyphs, one line height apart
        let shaped = shape("ab cd", letter, &LAYOUT).expect("ink");
        let tops: Vec<f32> = shaped.quads.iter().map(|q| q[2]).collect();

        assert_eq!(shaped.quads.len(), 4);
        assert_eq!(tops[0], tops[1]);
        assert!((tops[2] - tops[0] - (1.2 * EM) as f32).abs() < 1e-4, "{tops:?}");
        // One word never wraps
        assert_eq!(shape("abcd", letter, &LAYOUT).map(|s| s.quads.len()), Some(4));
    }

    #[test]
    fn a_text_is_centered_on_its_anchor_or_above_it() {
        let centered = shape("a", letter, &LAYOUT).expect("ink");
        let above = shape("a", letter, &TextLayout { above: true, ..LAYOUT }).expect("ink");

        assert_eq!(centered.bounds, [-5.0, -5.0, 5.0, 5.0]);
        assert_eq!(above.bounds, [-5.0, -10.0, 5.0, 0.0]);
        // Its quad: the bitmap with its buffer, its place in the page, the scale of the shaped size
        assert_eq!(
            &centered.quads[0][1..],
            &[-8.0, -8.0, 16.0, 16.0, 0.0, 0.0, 16.0, 16.0, 1.0, 0.0]
        );
        // Twice the size: twice the box, the same texels
        let double = shape(
            "a",
            letter,
            &TextLayout {
                size: 2.0 * EM,
                ..LAYOUT
            },
        )
        .expect("ink");

        assert_eq!(double.bounds, [-10.0, -10.0, 10.0, 10.0]);
        assert_eq!(&double.quads[0][5..10], &[0.0, 0.0, 16.0, 16.0, 2.0]);
    }

    #[test]
    fn a_text_without_ink_is_not_shaped() {
        assert_eq!(shape("  ", letter, &LAYOUT), None);
        assert_eq!(shape("a", |_| None, &LAYOUT), None);
    }
}
