//! A label's text shaped with signed distance field glyphs (`MapLibre`'s glyph format: each glyph a signed distance
//! field of 24 px with a buffer of 3 px around its ink): its parts (each its scale and font, `MapLibre`'s `format`),
//! its lines cut at `\n` and wrapped at their spaces past `text-max-width`, each line centered, the block placed around
//! the anchor by `text-anchor` and moved by `text-offset`; one quad per glyph, as the labels' layer uploads them, its ink
//! box and its layout box (what an icon fitted to the text frames). The glyphs' metrics are the caller's (`isard-layers`'
//! `labels::glyphs` reads them from their ranges); this knows no file. Checked against the page's shaping it replaces
//! (`tests/fixtures/text-shaping.json`, `tests/text_shaping.rs`).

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

/// Where a text stands around its anchor (`MapLibre`'s `text-anchor`): the side or corner of its ink box at the anchor
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Anchor {
    /// The box's middle
    #[default]
    Center,
    /// The middle of its top side
    Top,
    /// The middle of its bottom side
    Bottom,
    /// The middle of its left side
    Left,
    /// The middle of its right side
    Right,
    /// Its top left corner
    TopLeft,
    /// Its top right corner
    TopRight,
    /// Its bottom left corner
    BottomLeft,
    /// Its bottom right corner
    BottomRight,
}

impl Anchor {
    /// The anchor a style names (`"top-left"`…), the center for any other name
    #[must_use]
    pub fn from_name(name: &str) -> Self {
        match name {
            "top" => Self::Top,
            "bottom" => Self::Bottom,
            "left" => Self::Left,
            "right" => Self::Right,
            "top-left" => Self::TopLeft,
            "top-right" => Self::TopRight,
            "bottom-left" => Self::BottomLeft,
            "bottom-right" => Self::BottomRight,
            _ => Self::Center,
        }
    }

    /// Whether the box's left side, or its right side, is at the anchor
    fn left_or_right(self) -> (bool, bool) {
        (
            matches!(self, Self::Left | Self::TopLeft | Self::BottomLeft),
            matches!(self, Self::Right | Self::TopRight | Self::BottomRight),
        )
    }

    /// Whether the box's top side, or its bottom side, is at the anchor
    fn top_or_bottom(self) -> (bool, bool) {
        (
            matches!(self, Self::Top | Self::TopLeft | Self::TopRight),
            matches!(self, Self::Bottom | Self::BottomLeft | Self::BottomRight),
        )
    }
}

/// How a label's text is laid out (`MapLibre`'s `text-size`, `text-max-width`, `text-line-height`, `text-anchor`,
/// `text-offset`)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextLayout {
    /// The text's size (CSS pixels)
    pub size: f64,
    /// Past this width (ems) a line wraps at its last space
    pub max_width: f64,
    /// From one baseline to the next (ems)
    pub line_height: f64,
    /// Where the text stands around its anchor
    pub anchor: Anchor,
    /// How far it is moved from there (ems, right and down)
    pub offset: [f64; 2],
}

/// A run of a text with its own scale and font (`MapLibre`'s `format` with `font-scale` and `text-font`)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextPart<'a, Font> {
    /// Its characters
    pub text: &'a str,
    /// Its size against the text's
    pub scale: f64,
    /// Its font, as the caller names fonts
    pub font: Font,
}

/// A text shaped: its glyphs' quads (`QUAD_FLOATS` each: the label 0, to be set, and no turn), its ink's box and its
/// layout box, CSS pixels from the anchor
#[derive(Clone, Debug, PartialEq)]
pub struct Shaped {
    /// One quad per glyph with ink
    pub quads: Vec<[f32; QUAD_FLOATS]>,
    /// Its ink's box: left, top, right, bottom
    pub bounds: [f32; 4],
    /// Its layout box: its widest line's advances across, its lines' height (`line_height` each) down, centered on its
    /// ink (what an icon fitted to the text frames)
    pub layout: [f32; 4],
}

/// A character of a text as it is shaped: its glyph, its part's scale, whether it is a space
#[derive(Clone, Copy)]
struct Char {
    glyph: Option<Placed>,
    scale: f64,
    space: bool,
}

impl Char {
    /// How far the pen moves past it (pixels at `EM`): its glyph's advance, a quarter of an em for a space without one
    fn advance(&self) -> f64 {
        let advance = self
            .glyph
            .map_or(if self.space { EM / 4.0 } else { 0.0 }, |g| f64::from(g.advance));

        advance * self.scale
    }
}

/// A line's characters cut into the lines that fit `limit` (pixels at `EM`), greedily at their last space before it;
/// a word longer than the limit stays whole
fn wrap(line: Vec<Char>, limit: f64, wrapped: &mut Vec<Vec<Char>>) {
    let mut current = Vec::new();
    let mut width = 0.0;
    let mut last_space = None;

    for c in line {
        current.push(c);
        width += c.advance();
        if c.space {
            last_space = Some(current.len() - 1);
        }
        if width > limit
            && let Some(space) = last_space.filter(|&s| s > 0)
        {
            let rest = current.split_off(space + 1);

            current.pop();
            wrapped.push(std::mem::replace(&mut current, rest));
            width = current.iter().map(Char::advance).sum();
            last_space = None;
        }
    }
    wrapped.push(current);
}

/// A text's glyphs on their lines, placed around the anchor by their ink's box. `glyph` gives a character's glyph in a
/// font, None for one the font lacks (a space then moves the pen by a quarter of an em, another character not at
/// all). None if no glyph has ink
#[must_use]
pub fn shape<Font: Copy>(
    parts: &[TextPart<'_, Font>],
    glyph: impl Fn(Font, char) -> Option<Placed>,
    layout: &TextLayout,
) -> Option<Shaped> {
    let k = layout.size / EM;
    let buffer = f64::from(BUFFER);

    // The characters with their glyphs, cut at the new lines, then wrapped
    let mut lines: Vec<Vec<Char>> = vec![Vec::new()];

    for part in parts {
        for c in part.text.chars() {
            if c == '\n' {
                lines.push(Vec::new());
                continue;
            }
            if let Some(line) = lines.last_mut() {
                line.push(Char {
                    glyph: glyph(part.font, c),
                    scale: part.scale,
                    space: c.is_whitespace(),
                });
            }
        }
    }

    let mut wrapped = Vec::new();

    for line in lines {
        wrap(line, layout.max_width * EM, &mut wrapped);
    }

    // The glyphs on their lines, each line centered on x = 0, in pixels at `EM`: each quad's corner, size, place in
    // the page (its bitmap's texels and their corner) and its scale
    let mut quads: Vec<(DVec2, DVec2, DVec2, f64)> = Vec::new();
    let (mut lo, mut hi) = (DVec2::INFINITY, DVec2::NEG_INFINITY);
    let (mut baseline, mut widest, mut height) = (0.0, 0.0_f64, 0.0);

    for (i, line) in wrapped.iter().enumerate() {
        let scale = line.iter().map(|c| c.scale).fold(1.0, f64::max);

        if i > 0 {
            baseline += layout.line_height * EM * scale;
        }
        height += layout.line_height * EM * scale;

        let width: f64 = line.iter().map(Char::advance).sum();
        let mut pen = -width / 2.0;

        widest = widest.max(width);
        for c in line {
            if let Some(g) = c.glyph
                && let Some((u, v)) = g.at
                && g.width > 0
            {
                let corner = DVec2::new(
                    pen + (f64::from(g.left) - buffer) * c.scale,
                    baseline - (f64::from(g.top) + buffer) * c.scale,
                );
                let texels = DVec2::new(f64::from(g.width), f64::from(g.height)) + 2.0 * buffer;

                quads.push((corner, texels, DVec2::new(f64::from(u), f64::from(v)), c.scale));
                lo = lo.min(corner + buffer * c.scale);
                hi = hi.max(corner + texels * c.scale - buffer * c.scale);
            }
            pen += c.advance();
        }
    }
    if quads.is_empty() {
        return None;
    }

    // The side of the ink box at the anchor: its start, its end or its middle
    let offset_to = |(at_start, at_end): (bool, bool), lo: f64, hi: f64| {
        if at_start {
            -lo
        } else if at_end {
            -hi
        } else {
            -(lo + hi) / 2.0
        }
    };
    let shift = DVec2::new(
        offset_to(layout.anchor.left_or_right(), lo.x, hi.x),
        offset_to(layout.anchor.top_or_bottom(), lo.y, hi.y),
    ) + DVec2::from(layout.offset) * EM;
    let middle = f64::midpoint(lo.y, hi.y) + shift.y;
    let height = height.max(hi.y - lo.y);
    let (ink_lo, ink_hi) = ((lo + shift) * k, (hi + shift) * k);

    Some(Shaped {
        quads: quads
            .into_iter()
            .map(|(corner, texels, uv, scale)| {
                // The box at the text's size, its place in the page in texels at `EM`
                let (at, size, end) = ((corner + shift) * k, texels * scale * k, uv + texels);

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
                    (scale * k) as f32,
                    0.0,
                ]
            })
            .collect(),
        bounds: [ink_lo.x as f32, ink_lo.y as f32, ink_hi.x as f32, ink_hi.y as f32],
        layout: [
            ((shift.x - widest / 2.0) * k) as f32,
            ((middle - height / 2.0) * k) as f32,
            ((shift.x + widest / 2.0) * k) as f32,
            ((middle + height / 2.0) * k) as f32,
        ],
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
        anchor: Anchor::Center,
        offset: [0.0, 0.0],
    };

    /// A text of one part
    fn one(text: &str) -> [TextPart<'_, ()>; 1] {
        [TextPart {
            text,
            scale: 1.0,
            font: (),
        }]
    }

    /// The test glyph in any font
    fn any(_: (), c: char) -> Option<Placed> {
        letter(c)
    }

    #[test]
    fn a_text_wraps_at_its_spaces_past_its_width() {
        // "ab cd" is 54 px across, over an em of 24: two lines of two glyphs, one line height apart
        let shaped = shape(&one("ab cd"), any, &LAYOUT).expect("ink");
        let tops: Vec<f32> = shaped.quads.iter().map(|q| q[2]).collect();

        assert_eq!(shaped.quads.len(), 4);
        assert_eq!(tops[0], tops[1]);
        assert!((tops[2] - tops[0] - (1.2 * EM) as f32).abs() < 1e-4, "{tops:?}");
        // One word never wraps
        assert_eq!(shape(&one("abcd"), any, &LAYOUT).map(|s| s.quads.len()), Some(4));
    }

    #[test]
    fn a_text_is_centered_on_its_anchor_or_above_it() {
        let centered = shape(&one("a"), any, &LAYOUT).expect("ink");
        let above = shape(
            &one("a"),
            any,
            &TextLayout {
                anchor: Anchor::Bottom,
                ..LAYOUT
            },
        )
        .expect("ink");

        assert_eq!(centered.bounds, [-5.0, -5.0, 5.0, 5.0]);
        assert_eq!(above.bounds, [-5.0, -10.0, 5.0, 0.0]);
        // Its quad: the bitmap with its buffer, its place in the page, the scale of the shaped size
        assert_eq!(
            &centered.quads[0][1..],
            &[-8.0, -8.0, 16.0, 16.0, 0.0, 0.0, 16.0, 16.0, 1.0, 0.0]
        );
        // Twice the size: twice the box, the same texels
        let double = shape(
            &one("a"),
            any,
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
        assert_eq!(shape(&one("  "), any, &LAYOUT), None);
        assert_eq!(shape(&one("a"), |(), _| None, &LAYOUT), None);
    }
}
