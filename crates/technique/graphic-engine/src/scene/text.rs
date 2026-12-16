//! A label's text shaped with signed distance field glyphs (`MapLibre`'s glyph format: each glyph a signed distance
//! field of 24 px with a buffer of 3 px around its ink): its lines wrapped at their spaces, its glyphs placed around the
//! anchor, one quad each, as the labels' layer uploads them. The glyphs' metrics are the caller's (`isard-layers`'
//! `labels::glyphs` reads them from their ranges); this knows no file and no font.

use glam::DVec2;

/// The floats of a glyph's or an icon's quad: its label, its box (x, y, width, height, CSS pixels from the anchor), its
/// place in its atlas (u0, v0, u1, v1, texels), its font scale, its turn
pub const QUAD_FLOATS: usize = 11;
/// Size the glyphs are drawn at in the files (pixels)
pub const EM: f64 = 24.0;
/// The buffer round each glyph's ink in its bitmap (pixels)
pub const BUFFER: u32 = 3;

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
