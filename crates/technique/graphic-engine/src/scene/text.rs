//! A label's text shaped with signed distance field glyphs (`MapLibre`'s glyph format: each glyph a signed distance
//! field of 24 px with a buffer of 3 px around its ink): its parts (each its scale and font, `MapLibre`'s `format`),
//! its lines cut at `\n` and wrapped at their spaces past `text-max-width`, each line centered, the block placed around
//! the anchor by `text-anchor` and moved by `text-offset`; one quad per glyph, as the labels' layer uploads them, its ink
//! box and its layout box (what an icon fitted to the text frames); an icon laid out around the same anchor, or stretched
//! to its text (`layout_icon`, `MapLibre`'s `icon-text-fit`). The glyphs' metrics are the caller's (`isard-layers`'
//! `labels::glyphs` reads them from their ranges); this knows no file. Checked against recorded shapings
//! (`data/text-shaping.json`, `tests/text_shaping.rs`) and icon layouts (`data/icon-layout.json`,
//! `tests/icon_layout.rs`).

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
/// (isard's own choice: `MapLibre` places the layout box)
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

/// How a label's text is laid out (`MapLibre`'s `text-size`, `text-max-width`, `text-line-height`,
/// `text-letter-spacing`, `text-anchor`, `text-offset`)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextLayout {
    /// The text's size (CSS pixels)
    pub size: f64,
    /// Past this width (ems) a line wraps at its last space
    pub max_width: f64,
    /// From one baseline to the next (ems)
    pub line_height: f64,
    /// Added to each character's advance (ems)
    pub letter_spacing: f64,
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
    /// Added to its advance, whatever its scale (pixels at `EM`)
    spacing: f64,
    space: bool,
}

impl Char {
    /// How far the pen moves past it (pixels at `EM`): its glyph's advance, a quarter of an em for a space without one,
    /// then the letter spacing
    fn advance(&self) -> f64 {
        let advance = self
            .glyph
            .map_or(if self.space { EM / 4.0 } else { 0.0 }, |g| f64::from(g.advance));

        advance * self.scale + self.spacing
    }
}

/// A line's characters cut into the lines that fit `limit` (pixels at `EM`), greedily at their last space before it
/// (isard's own choice: `MapLibre` balances the lines' lengths), the spaces round each line left out; a word longer
/// than the limit stays whole
fn wrap(line: Vec<Char>, limit: f64, wrapped: &mut Vec<Vec<Char>>) {
    let first = wrapped.len();
    let mut current = Vec::new();
    let mut width = 0.0;
    let mut last_space = None;

    for c in without_outer_spaces(line) {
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
    for line in &mut wrapped[first..] {
        *line = without_outer_spaces(std::mem::take(line));
    }
}

fn without_outer_spaces(mut line: Vec<Char>) -> Vec<Char> {
    while line.last().is_some_and(|c| c.space) {
        line.pop();
    }

    let start = line.iter().position(|c| !c.space).unwrap_or(0);

    line.drain(..start);
    line
}

/// Whether a text's letters can be spaced: not in Arabic, whose letters join. `MapLibre`'s
/// `allowsLetterSpacing` asks it of every cursive script; isard knows Arabic's blocks alone
#[must_use]
pub fn allows_letter_spacing(text: &str) -> bool {
    !text.chars().any(|c| {
        matches!(
            c,
            '\u{600}'..='\u{6ff}'
                | '\u{750}'..='\u{77f}'
                | '\u{8a0}'..='\u{8ff}'
                | '\u{fb50}'..='\u{fdff}'
                | '\u{fe70}'..='\u{feff}'
        )
    })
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
                    spacing: layout.letter_spacing * EM,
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

        // Without the spacing after its last letter
        let width = line.iter().map(Char::advance).sum::<f64>() - line.last().map_or(0.0, |c| c.spacing);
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

/// An image of a sprite as an icon is laid out with it: its place in the icon atlas (texels), its size (image pixels),
/// its pixels per CSS pixel, whether it is a distance field (tinted by the style), and how it stretches around a text
/// (`MapLibre`'s `stretchX`, `stretchY`, `content`)
#[derive(Clone, Debug, Default, PartialEq)]
pub struct IconImage {
    /// Its top left corner in the atlas
    pub at: [f64; 2],
    /// Its width (image pixels)
    pub width: f64,
    /// Its height (image pixels)
    pub height: f64,
    /// Its image pixels per CSS pixel
    pub pixel_ratio: f64,
    /// Whether it is a signed distance field
    pub sdf: bool,
    /// The spans of its width that stretch (image pixels); none: all of it
    pub stretch_x: Vec<[f64; 2]>,
    /// The spans of its height that stretch (image pixels); none: all of it
    pub stretch_y: Vec<[f64; 2]>,
    /// The box its text goes in (left, top, right, bottom, image pixels); none: all of it
    pub content: Option<[f64; 4]>,
}

/// Which sides of its text an icon is stretched to (`MapLibre`'s `icon-text-fit`)
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum IconFit {
    /// Not stretched: placed by its anchor and offset
    #[default]
    None,
    /// Across the text, its height its own
    Width,
    /// Down the text, its width its own
    Height,
    /// Around the text
    Both,
}

impl IconFit {
    /// The fit a style names (`"width"`, `"height"`, `"both"`), none for any other name
    #[must_use]
    pub fn from_name(name: &str) -> Self {
        match name {
            "width" => Self::Width,
            "height" => Self::Height,
            "both" => Self::Both,
            _ => Self::None,
        }
    }
}

/// How an icon is laid out (`MapLibre`'s `icon-size`, `icon-anchor`, `icon-offset`, `icon-rotate`, `icon-text-fit`,
/// `icon-text-fit-padding`)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IconLayout {
    /// The image's scale
    pub size: f64,
    /// Where it stands around its anchor
    pub anchor: Anchor,
    /// How far it is moved from there (CSS pixels at size 1)
    pub offset: [f64; 2],
    /// Its turn (degrees, clockwise)
    pub rotate: f64,
    /// Which sides of its text it is stretched to
    pub fit: IconFit,
    /// Room round its text when stretched: top, right, bottom, left (CSS pixels)
    pub padding: [f64; 4],
    /// Its text's layout box (`Shaped::layout`), if the label has a text
    pub text: Option<[f32; 4]>,
}

/// An icon laid out: its quads (`QUAD_FLOATS` each: the label 0, to be set, its box, its place in the atlas, -1 for an
/// image or -2 for a distance field, its turn in radians) and the box of its turned corners, CSS pixels from the anchor
#[derive(Clone, Debug, PartialEq)]
pub struct LaidIcon {
    /// One quad per piece of the image
    pub quads: Vec<[f32; QUAD_FLOATS]>,
    /// The box of its turned corners: left, top, right, bottom
    pub bounds: [f32; 4],
}

/// The pieces of an image along one axis: its start and end in the image, then laid out (CSS pixels)
type Pieces = Vec<[f64; 4]>;

/// An axis of an icon stretched to `lo`…`hi` (CSS pixels): its content (the whole image if none) spans them, its
/// stretchable zones (the whole image if none) taking the room its fixed parts (at `scale` CSS pixels per image pixel)
/// leave
fn stretch(length: f64, zones: &[[f64; 2]], content: Option<[f64; 2]>, lo: f64, hi: f64, scale: f64) -> Pieces {
    let within = |v: f64| v.clamp(0.0, length);
    let whole = [[0.0, length]];
    let spans: Vec<[f64; 2]> = (if zones.is_empty() { &whole[..] } else { zones })
        .iter()
        .map(|&[a, b]| [within(a.min(b)), within(a.max(b))])
        .filter(|[a, b]| b > a)
        .collect();
    let mut cuts: Vec<f64> = [0.0, length]
        .into_iter()
        .chain(spans.iter().flatten().copied())
        .collect();

    cuts.sort_by(f64::total_cmp);
    cuts.dedup();

    // Each piece between two cuts, stretchable if a zone holds it
    let pieces: Vec<(f64, f64, bool)> = cuts
        .windows(2)
        .map(|w| (w[0], w[1], spans.iter().any(|&[s, e]| s <= w[0] && w[1] <= e)))
        .collect();
    let [c0, c1] = content.map_or([0.0, length], |[a, b]| [within(a), within(b)]);
    let overlap = |a: f64, b: f64| (b.min(c1) - a.max(c0)).max(0.0);
    let stretchable: f64 = pieces.iter().filter(|p| p.2).map(|&(a, b, _)| overlap(a, b)).sum();
    let fixed = c1 - c0 - stretchable;
    // CSS pixels per stretchable image pixel: what the content's fixed parts leave of the room
    let k = if stretchable > 0.0 {
        ((hi - lo - fixed * scale) / stretchable).max(0.0)
    } else {
        scale
    };
    // Where an image coordinate is laid out
    let at = |x: f64| -> f64 {
        pieces
            .iter()
            .map(|&(a, b, s)| (x.min(b) - a).max(0.0) * if s { k } else { scale })
            .sum()
    };
    let origin = lo - at(c0);

    pieces
        .iter()
        .map(|&(a, b, _)| [a, b, origin + at(a), origin + at(b)])
        .collect()
}

/// Where an anchor's side lies along an axis of the icon: at its start 0, at its end 1, else the middle
fn align((start, end): (bool, bool)) -> f64 {
    if start {
        0.0
    } else if end {
        1.0
    } else {
        0.5
    }
}

/// An icon laid out around its anchor: placed by its anchor and offset, or stretched to its text. None if no piece has
/// an area
#[must_use]
pub fn layout_icon(icon: &IconImage, layout: &IconLayout) -> Option<LaidIcon> {
    let (w, h) = (icon.width, icon.height);
    let (xs, ys): (Pieces, Pieces) = match layout.text {
        Some(text) if layout.fit != IconFit::None => {
            let [top, right, bottom, left] = layout.padding;
            let [right_by, down_by] = layout.offset.map(|offset| offset * layout.size);
            let [x0, y0, x1, y1] = [
                f64::from(text[0]) - left + right_by,
                f64::from(text[1]) - top + down_by,
                f64::from(text[2]) + right + right_by,
                f64::from(text[3]) + bottom + down_by,
            ];
            // The fixed parts at the image's own size; an axis not stretched at the icon's size, centered on the text
            let own = 1.0 / icon.pixel_ratio;
            let scaled = layout.size / icon.pixel_ratio;
            let centered = |length: f64, lo: f64, hi: f64| {
                let middle = f64::midpoint(lo, hi);

                vec![[
                    0.0,
                    length,
                    middle - length * scaled / 2.0,
                    middle + length * scaled / 2.0,
                ]]
            };
            let content = icon.content;
            let across = if layout.fit == IconFit::Height {
                centered(w, x0, x1)
            } else {
                stretch(w, &icon.stretch_x, content.map(|c| [c[0], c[2]]), x0, x1, own)
            };
            let down = if layout.fit == IconFit::Width {
                centered(h, y0, y1)
            } else {
                stretch(h, &icon.stretch_y, content.map(|c| [c[1], c[3]]), y0, y1, own)
            };

            (across, down)
        }
        _ => {
            let (dw, dh) = (w / icon.pixel_ratio * layout.size, h / icon.pixel_ratio * layout.size);
            let left = layout.offset[0] * layout.size - dw * align(layout.anchor.left_or_right());
            let top = layout.offset[1] * layout.size - dh * align(layout.anchor.top_or_bottom());

            (vec![[0.0, w, left, left + dw]], vec![[0.0, h, top, top + dh]])
        }
    };
    let angle = layout.rotate.to_radians();
    let (sin, cos) = angle.sin_cos();
    let kind = if icon.sdf { -2.0 } else { -1.0 };
    let [u, v] = icon.at;
    let mut quads = Vec::new();
    let (mut lo, mut hi) = (DVec2::INFINITY, DVec2::NEG_INFINITY);

    for &[v0, v1, top, bottom] in &ys {
        for &[u0, u1, left, right] in &xs {
            if right <= left || bottom <= top {
                continue;
            }
            quads.push([
                0.0,
                left as f32,
                top as f32,
                (right - left) as f32,
                (bottom - top) as f32,
                (u + u0) as f32,
                (v + v0) as f32,
                (u + u1) as f32,
                (v + v1) as f32,
                kind,
                angle as f32,
            ]);
            // The box of the turned corners
            for (x, y) in [(left, top), (right, top), (left, bottom), (right, bottom)] {
                let turned = DVec2::new(x * cos - y * sin, x * sin + y * cos);

                lo = lo.min(turned);
                hi = hi.max(turned);
            }
        }
    }

    (!quads.is_empty()).then_some(LaidIcon {
        quads,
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
        letter_spacing: 0.0,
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
    fn the_spaces_round_a_line_take_no_room() {
        let layout = |text: &str| shape(&one(text), any, &LAYOUT).expect("ink").layout;

        assert_eq!(layout("ab \ncd"), layout("ab\ncd"));
        assert_eq!(layout("ab  cd"), layout("ab cd"));
    }

    #[test]
    fn letters_are_spaced_between_them_only() {
        let layout = |letter_spacing| TextLayout {
            letter_spacing,
            max_width: 10.0,
            ..LAYOUT
        };
        let width = |letter_spacing| {
            let shaped = shape(&one("abc"), any, &layout(letter_spacing)).expect("ink");

            shaped.layout[2] - shaped.layout[0]
        };

        assert!((width(0.5) - width(0.0) - EM as f32).abs() < 1e-4);
        assert!(allows_letter_spacing("Océan Atlantique"));
        assert!(!allows_letter_spacing("المغرب"));
    }

    #[test]
    fn a_text_without_ink_is_not_shaped() {
        assert_eq!(shape(&one("  "), any, &LAYOUT), None);
        assert_eq!(shape(&one("a"), |(), _| None, &LAYOUT), None);
    }
}
