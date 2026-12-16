//! From the page's arrays to what a symbol layer uploads: the labels, the table of their colors and the quads of
//! their glyphs and icons, whatever the lengths of the arrays.

use super::{LABEL_FLOATS, Label, QUAD_FLOATS, Quad, TEXELS, flag};
use glam::DVec2;
use isard_data::style::layer::stops_of;
use isard_graphic_engine::scene;
use std::ops::Range;

// Where each part of a label's style lies among its `LABEL_FLOATS`
/// Fill RGBA, halo RGBA
const COLORS: Range<usize> = 0..8;
/// Halo width (CSS pixels)
const HALO_WIDTH: usize = 8;
/// Flags (`flag`)
const FLAGS: usize = 9;
/// Direction (Mercator, two floats)
const DIRECTION: usize = 10;
/// The text's scale as zoom stops
const TEXT_SIZE: Range<usize> = 12..20;
/// The icon's box
const ICON_BOX: Range<usize> = 20..24;
/// The icon's color
const ICON_COLOR: Range<usize> = 24..28;
/// The icon's scale as zoom stops
const ICON_SIZE: Range<usize> = 28..36;
/// Height over the ground (metres)
const HEIGHT: usize = 36;
/// The text's number in the layer (0: none)
const TEXT_NUMBER: usize = 37;
/// The distance within which the same text does not show again (CSS pixels, 0: no limit)
const REPEAT_DISTANCE: usize = 38;
/// Scale 1 at every zoom: what a scale whose stops are not numbers takes
const UNIT_STOPS: [[f32; 4]; 2] = [[0.0; 4], [1.0; 4]];

/// A text label's style (`LABEL_FLOATS`) with `fill` and a halo of `halo_width` CSS pixels in `halo` (RGBA): no
/// direction, no icon, its shaped size at every zoom, on the ground. The style a native host gives a label, read back
/// by `build` from the same places
#[must_use]
pub fn text_style(fill: [f32; 4], halo: [f32; 4], halo_width: f32) -> [f32; LABEL_FLOATS] {
    let mut style = [0f32; LABEL_FLOATS];
    let unit = [UNIT_STOPS[0], UNIT_STOPS[1]].concat();

    style[COLORS][..4].copy_from_slice(&fill);
    style[COLORS][4..].copy_from_slice(&halo);
    style[HALO_WIDTH] = halo_width;
    style[FLAGS] = flag::TEXT as f32;
    style[TEXT_SIZE].copy_from_slice(&unit);
    style[ICON_SIZE].copy_from_slice(&unit);

    style
}

/// Labels as a symbol layer takes them (`Labels::set`), ready to upload
pub struct Built {
    /// The labels, as many as the anchors, boxes and styles all describe
    pub labels: Vec<Label>,
    /// Per label: offset and height, fill, halo, halo width, icon color (`TEXELS` RGBA32F texels)
    pub table: Vec<f32>,
    /// The glyph and icon quads of these labels
    pub quads: Vec<Quad>,
    /// Bounds of the anchors (Mercator)
    pub min: DVec2,
    /// Bounds of the anchors (Mercator)
    pub max: DVec2,
    /// Middle of the bounds, the origin of the offsets in the table
    pub origin: DVec2,
    /// The glyphs of the curved texts (the slots of the glyph table)
    pub curved: usize,
}

/// The lines of the curved texts, one after the other in `paths`: for each label its number of points, the index of
/// its anchor among them, then the points (Mercator, interleaved); a line that is short, cut or of no number is none
fn paths_of(paths: &[f64], n: usize) -> Vec<(Vec<DVec2>, usize)> {
    let mut at = 0;

    (0..n)
        .map(|_| {
            let count = paths.get(at).copied().unwrap_or(0.0);
            let anchor = paths.get(at.saturating_add(1)).copied().unwrap_or(0.0);
            let points = if count.is_finite() && count >= 0.0 {
                count as usize
            } else {
                0
            };
            // A count past the array's end is cut short (and none), not an overflow
            let start = at.saturating_add(2);
            let end = points.saturating_mul(2).saturating_add(start);
            let line = paths.get(start..end).map(scene::points);

            at = end;
            match line {
                Some(line) if points >= 2 && anchor >= 0.0 && (anchor as usize) < points => (line, anchor as usize),
                _ => (Vec::new(), 0),
            }
        })
        .collect()
}

/// The labels of a symbol layer, from the page's arrays of any lengths (as many labels as all three describe) and quads
/// of any label numbers (those of no label left out): anchors (Mercator, interleaved), their texts' boxes (4 floats
/// each), styles (`LABEL_FLOATS` each), glyph and icon quads (`QUAD_FLOATS` each) and the lines of their curved texts
/// (`paths`, see `paths_of`)
#[must_use]
pub fn build(anchors: &[f64], boxes: &[f32], styles: &[f32], quads: &[f32], paths: &[f64]) -> Built {
    let n = (anchors.len() / 2)
        .min(boxes.len() / 4)
        .min(styles.len() / LABEL_FLOATS);
    let mut merc = scene::points(anchors);

    merc.truncate(n);

    let (min, max) = scene::bounds(&merc).unwrap_or((DVec2::ZERO, DVec2::ZERO));
    let origin = (min + max) / 2.0;
    let mut lines = paths_of(paths, n);
    let styles = styles.as_chunks::<LABEL_FLOATS>().0;
    let mut labels: Vec<Label> = merc
        .iter()
        .zip(styles)
        .zip(boxes.as_chunks::<4>().0)
        .zip(&mut lines)
        .map(|(((&m, style), &rect), line)| {
            let (path, path_anchor) = std::mem::take(line);
            // A flag that is not a number is none; a curved text needs its line
            let flags = style[FLAGS].clamp(0.0, 65535.0) as u32;
            let flags = if path.is_empty() {
                flags & !flag::TEXT_CURVED
            } else {
                flags
            };

            Label {
                merc: m,
                rect,
                icon: style[ICON_BOX].try_into().unwrap_or_default(),
                flags,
                direction: DVec2::new(f64::from(style[DIRECTION]), f64::from(style[DIRECTION + 1])),
                size: stops_of(&style[TEXT_SIZE]).unwrap_or(UNIT_STOPS),
                icon_size: stops_of(&style[ICON_SIZE]).unwrap_or(UNIT_STOPS),
                height: f64::from(style[HEIGHT]).max(0.0),
                path,
                path_anchor,
                glyphs: Vec::new(),
                // Not a number or negative: none
                text: style[TEXT_NUMBER].clamp(0.0, 16_777_216.0) as u32,
                repeat: style[REPEAT_DISTANCE].max(0.0),
            }
        })
        .collect();
    // Per label: offset and height, fill, halo, halo width, icon color
    let mut table = vec![0f32; n * TEXELS * 4];

    for ((m, style), texels) in merc.iter().zip(styles).zip(table.as_chunks_mut::<{ TEXELS * 4 }>().0) {
        let offset = (*m - origin).as_vec2();

        texels[..3].copy_from_slice(&[offset.x, offset.y, style[HEIGHT].max(0.0)]);
        texels[4..12].copy_from_slice(&style[COLORS]);
        texels[12] = style[HALO_WIDTH];
        texels[16..20].copy_from_slice(&style[ICON_COLOR]);
    }

    let mut data: Vec<Quad> = quads
        .as_chunks::<QUAD_FLOATS>()
        .0
        .iter()
        .filter(|q| (q[0] as usize) < n)
        .map(|q| Quad {
            label: q[0] as u32,
            rect: [q[1], q[2], q[3], q[4]],
            uv: [q[5], q[6], q[7], q[8]],
            scale: q[9],
            angle: q[10],
        })
        .collect();

    // The glyphs of the curved texts (not their icons), each with a slot of the glyph table: its index in the quad's
    // angle (a glyph's own turn is none), the table as long as these glyphs alone
    let mut curved = 0;

    for q in &mut data {
        if let Some(label) = labels.get_mut(q.label as usize)
            && label.flags & flag::TEXT_CURVED != 0
            && q.scale > 0.0
        {
            label.glyphs.push((curved, q.rect));
            q.angle = curved as f32;
            curved += 1;
        }
    }

    Built {
        labels,
        table,
        quads: data,
        min,
        max,
        origin,
        curved,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curved_texts_read_their_lines_and_glyphs() {
        let mut style = [0f32; LABEL_FLOATS];

        style[9] = (flag::TEXT | flag::TEXT_ALONG | flag::TEXT_CURVED) as f32;

        let glyph = |label: f32, x: f32| [label, x, -5.0, 8.0, 10.0, 0.0, 0.0, 1.0, 1.0, 1.0, 0.0];
        let quads = [glyph(0.0, -8.0), glyph(0.0, 0.0), glyph(1.0, 0.0)].concat();
        // The first label on a line of three points, its anchor the second; the second with none (0, 0)
        let paths = [3.0, 1.0, 0.1, 0.5, 0.5, 0.5, 0.9, 0.5, 0.0, 0.0];
        let built = build(
            &[0.5, 0.5, 0.6, 0.6],
            &[0.0; 8],
            &[style, style].concat(),
            &quads,
            &paths,
        );
        let [a, b] = &built.labels[..] else { panic!() };

        assert_eq!((a.path.len(), a.path_anchor), (3, 1));
        // Their slots in the glyph table, in their quads' angles
        assert_eq!(a.glyphs.iter().map(|g| g.0).collect::<Vec<_>>(), [0, 1]);
        assert_eq!((built.curved, built.quads[1].angle), (2, 1.0));
        assert_eq!(a.glyphs[0].1, [-8.0, -5.0, 8.0, 10.0]);
        // No line: not curved, no glyphs of its own
        assert!(b.path.is_empty() && b.flags & flag::TEXT_CURVED == 0 && b.glyphs.is_empty());
        // A line cut short, or its anchor past its points: none
        assert_eq!(
            build(&[0.5, 0.5], &[0.0; 4], &style, &quads, &[3.0, 1.0, 0.1, 0.5]).labels[0].path,
            []
        );
        assert_eq!(
            build(&[0.5, 0.5], &[0.0; 4], &style, &quads, &[2.0, 5.0, 0.1, 0.5, 0.2, 0.5]).labels[0].path,
            []
        );
        // A count past any array: none, and the labels after it none either
        let huge = build(
            &[0.5, 0.5, 0.6, 0.6],
            &[0.0; 8],
            &[style, style].concat(),
            &quads,
            &[1e300, 0.0, 0.1],
        );

        assert!(huge.labels.iter().all(|l| l.path.is_empty()));
    }

    #[test]
    fn labels_read_their_icons() {
        let mut style = [0f32; LABEL_FLOATS];

        style[9] = (flag::TEXT | flag::ICON | flag::ICON_ALONG) as f32;
        style[20..24].copy_from_slice(&[-6.0, -6.0, 6.0, 6.0]);
        style[24..28].copy_from_slice(&[0.2, 0.4, 0.6, 0.5]);
        style[28..36].copy_from_slice(&[0.0, 10.0, 20.0, 30.0, 1.0, 1.0, 2.0, 2.0]);

        let mut quad = [0f32; QUAD_FLOATS];

        quad[9] = -2.0;
        quad[10] = 1.5;

        let built = build(&[0.5, 0.5], &[0.0; 4], &style, &quad, &[]);
        let label = &built.labels[0];

        assert_eq!(label.flags, flag::TEXT | flag::ICON | flag::ICON_ALONG);
        assert_eq!(label.icon, [-6.0, -6.0, 6.0, 6.0]);
        assert_eq!(label.icon_size, [[0.0, 10.0, 20.0, 30.0], [1.0, 1.0, 2.0, 2.0]]);
        // The icon color in the fifth texel of the label
        assert_eq!(&built.table[16..20], &[0.2, 0.4, 0.6, 0.5]);
        // Its height over the ground beside its offset, and in the label
        style[36] = 12.5;
        assert_eq!(build(&[0.5, 0.5], &[0.0; 4], &style, &[], &[]).table[2], 12.5);
        assert!((build(&[0.5, 0.5], &[0.0; 4], &style, &[], &[]).labels[0].height - 12.5).abs() < 1e-9);
        assert_eq!((built.quads[0].scale, built.quads[0].angle), (-2.0, 1.5));
        // Flags that are not a number, or negative: none
        style[9] = f32::NAN;
        assert_eq!(build(&[0.5, 0.5], &[0.0; 4], &style, &[], &[]).labels[0].flags, 0);
        style[9] = -3.0;
        assert_eq!(build(&[0.5, 0.5], &[0.0; 4], &style, &[], &[]).labels[0].flags, 0);
    }

    #[test]
    fn malformed_labels_do_not_panic() {
        let style = [1.0f32; LABEL_FLOATS];
        // Two anchors (one not a number), one box, two styles: one label
        let built = build(
            &[0.5, 0.5, f64::NAN, 0.2],
            &[0.0, 0.0, 10.0, 5.0, 1.0],
            &[style, style].concat(),
            &[],
            &[],
        );

        assert_eq!(built.labels.len(), 1);
        assert_eq!(built.table.len(), TEXELS * 4);
        assert!(built.origin.is_finite());

        // Quads of no label (past it, negative, not a number: 0 as usize, the first) and a partial one
        let mut quads = vec![0f32; QUAD_FLOATS * 4 + 3];

        quads[QUAD_FLOATS] = 1.0;
        quads[QUAD_FLOATS * 2] = -5.0;
        quads[QUAD_FLOATS * 3] = f32::NAN;

        let built = build(&[0.5, 0.5], &[0.0; 4], &style, &quads, &[]);

        assert_eq!(built.quads.len(), 3);
        assert!(built.quads.iter().all(|q| q.label == 0));

        let none = build(&[], &[], &[], &quads, &[]);

        assert!(none.labels.is_empty() && none.quads.is_empty());
    }

    #[test]
    fn a_text_style_is_read_back_as_given() {
        let style = text_style([0.1, 0.2, 0.3, 1.0], [1.0; 4], 1.5);
        let built = build(&[0.0, 0.0], &[-1.0, -1.0, 1.0, 1.0], &style, &[], &[0.0, 0.0]);
        let label = &built.labels[0];

        assert_eq!(label.flags, flag::TEXT);
        assert_eq!((label.size, label.icon_size), (UNIT_STOPS, UNIT_STOPS));
        assert_eq!((label.direction, label.height), (DVec2::ZERO, 0.0));
        assert_eq!(&style[COLORS], &[0.1, 0.2, 0.3, 1.0, 1.0, 1.0, 1.0, 1.0]);
        assert_eq!(style[HALO_WIDTH], 1.5);
    }
}
