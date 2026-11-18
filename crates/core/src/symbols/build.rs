//! From the page's arrays to what a symbol layer uploads: the labels, the table of their colors and the quads of
//! their glyphs and icons, whatever the lengths of the arrays.

use super::{LABEL_FLOATS, Label, QUAD_FLOATS, Quad, TEXELS, flag};
use crate::style::stops_of;
use crate::view::anchor;
use glam::DVec2;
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
/// Scale 1 at every zoom: what a scale whose stops are not numbers takes
const UNIT_STOPS: [[f32; 4]; 2] = [[0.0; 4], [1.0; 4]];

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
            let line = paths.get(start..end).map(anchor::points);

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
    let mut merc = anchor::points(anchors);

    merc.truncate(n);

    let (min, max) = anchor::bounds(&merc).unwrap_or((DVec2::ZERO, DVec2::ZERO));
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
mod tests;
