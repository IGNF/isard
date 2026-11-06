//! What both engines' network layers share on the CPU: the style (`NetworkStyle`, from the 25 floats of
//! `setNetworkStyle`), the edges checked, the costs and scales as uploaded, the default ramp; and the levels of detail
//! of the new engine's (`levels`): each line simplified to half a pixel at a few zooms, cut into pieces and sorted by
//! square as the finest level, the coarsest still exact drawn at each zoom

use crate::mesh::pieces::{self, Lines, Pieces};
use crate::style::{RAMP_TEXELS, stops_of};
use glam::DVec2;
use std::borrow::Cow;

/// Stored for a closed way: Infinity does not survive every driver's float textures (some read it back as 0); the
/// shaders take values and costs from 1e29 up as unreachable
pub const CLOSED: f32 = 1e30;

/// Floats of a style for `setNetworkStyle`
pub const STYLE_FLOATS: usize = 25;

/// How a network layer is drawn (`setNetworkStyle`)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NetworkStyle {
    /// CSS pixels, as zoom stops (zooms, then values)
    pub width: [[f32; 4]; 2],
    /// Width of the halo, CSS pixels as zoom stops, 0 for none
    pub halo: [[f32; 4]; 2],
    /// Values above are drawn as unreached
    pub max: f32,
    /// Darker line every `contour` value units, 0 for none
    pub contour: f32,
    /// Opacity of the lines, 0-1
    pub opacity: f32,
    /// Opacity of the halo, 0-1
    pub halo_opacity: f32,
    /// Color of the unreached parts, RGBA 0-1
    pub unreached: [f32; 4],
    /// Share of the maximum over which the colors fade out before it
    pub fade: f32,
}

impl NetworkStyle {
    /// From the floats of `setNetworkStyle`
    #[must_use]
    pub fn from_floats(s: &[f32]) -> Option<Self> {
        let s: &[f32; STYLE_FLOATS] = s.get(..STYLE_FLOATS)?.try_into().ok()?;

        Some(Self {
            width: stops_of(&s[0..8])?,
            halo: stops_of(&s[8..16])?,
            max: s[16],
            contour: s[17],
            opacity: s[18],
            halo_opacity: s[19],
            unreached: [s[20], s[21], s[22], s[23]],
            fade: s[24],
        })
    }
}

/// Edges as node index pairs: an even count, every node among the `nodes`
///
/// # Errors
///
/// When the count is odd or an edge names a node past the last
pub fn check_edges(edges: &[u32], nodes: usize) -> Result<(), String> {
    if !edges.len().is_multiple_of(2) {
        return Err(format!("edges: node pairs expected, {} numbers", edges.len()));
    }
    if let Some(bad) = edges.iter().find(|&&i| i as usize >= nodes) {
        return Err(format!("edge to node {bad}, only {nodes} nodes"));
    }

    Ok(())
}

/// The costs as uploaded (two per edge, for `edges` edges at most): not a number or past `CLOSED`, closed
#[must_use]
pub fn clamp_costs(costs: &[f32], edges: usize) -> Vec<f32> {
    costs
        .iter()
        .take(edges * 2)
        .map(|&c| if c.is_nan() { CLOSED } else { c.min(CLOSED) })
        .collect()
}

/// The width factor of each of `edges` edges as uploaded: those given, 1 for the others (and one at least)
#[must_use]
pub fn scales(given: Option<&[f32]>, edges: usize) -> Vec<f32> {
    let mut all = vec![1.0f32; edges.max(1)];

    if let Some(s) = given {
        let n = s.len().min(all.len());

        all[..n].copy_from_slice(&s[..n]);
    }

    all
}

/// The ramp used without one given: green to red, five stops
const DEFAULT_RAMP: [[f32; 3]; 5] = [
    [0.000, 0.659, 0.420],
    [0.608, 0.827, 0.294],
    [1.000, 0.824, 0.247],
    [1.000, 0.549, 0.196],
    [0.910, 0.220, 0.310],
];

/// The ramp used without one given: `DEFAULT_RAMP` over `RAMP_TEXELS` RGBA texels
#[must_use]
pub fn default_ramp() -> Vec<u8> {
    let mut rgba = Vec::with_capacity(RAMP_TEXELS * 4);

    for i in 0..RAMP_TEXELS {
        let t = i as f32 / (RAMP_TEXELS - 1) as f32 * 4.0;
        let k = (t.floor() as usize).min(3);
        let f = t - k as f32;
        let (a, b) = (DEFAULT_RAMP[k], DEFAULT_RAMP[k + 1]);

        for c in 0..3 {
            rgba.push(((a[c] + (b[c] - a[c]) * f) * 255.0).round() as u8);
        }
        rgba.push(255);
    }

    rgba
}

/// The zooms the simplified levels serve up to, finest first, each simplified to half a pixel there; the level of
/// every point serves above the first
pub const LEVEL_ZOOMS: [f64; 3] = [13.0, 11.0, 9.0];

/// A level kept only if it has at most this share of the segments of the level finer than it (else that one serves):
/// each level's pieces take as much memory again as their share
const LEVEL_SHARE: f64 = 0.5;

/// A level of detail of a network
pub struct Level {
    /// Its edges cut into pieces, sorted by square
    pub pieces: Pieces,
    /// Drawn up to this zoom
    pub max_zoom: f64,
}

/// A line's points kept within `tolerance` of it (Douglas-Peucker), its ends always
#[must_use]
pub fn simplify(points: &[DVec2], tolerance: f64) -> Vec<DVec2> {
    let mut out = Vec::new();

    simplify_into(points, tolerance, &mut out, &mut Scratch::default());

    out
}

/// What `simplify_into` reuses from line to line (millions of short lines): whether each point is kept, the ranges
/// still to split
#[derive(Default)]
struct Scratch {
    keep: Vec<bool>,
    stack: Vec<(usize, usize)>,
}

/// `simplify`, its points pushed onto `out`
fn simplify_into(points: &[DVec2], tolerance: f64, out: &mut Vec<DVec2>, scratch: &mut Scratch) {
    if points.len() <= 2 {
        out.extend_from_slice(points);
        return;
    }

    let Scratch { keep, stack } = scratch;

    keep.clear();
    keep.resize(points.len(), false);
    keep[0] = true;
    keep[points.len() - 1] = true;
    stack.push((0, points.len() - 1));
    while let Some((a, b)) = stack.pop() {
        let pa = points[a];
        let chord = points[b] - pa;
        let length = chord.length();
        // The point between them farthest from their chord (from `pa` if they are the same point)
        let mut far = a;
        let mut distance = 0.0;

        for (i, &p) in points.iter().enumerate().take(b).skip(a + 1) {
            let v = p - pa;
            let off = if length > 0.0 {
                (v.perp_dot(chord) / length).abs()
            } else {
                v.length()
            };

            if off > distance {
                far = i;
                distance = off;
            }
        }

        if distance > tolerance {
            keep[far] = true;
            stack.push((a, far));
            stack.push((far, b));
        }
    }
    out.extend(points.iter().zip(keep.iter()).filter_map(|(p, &k)| k.then_some(*p)));
}

/// The levels of detail of a network, finest first: every point (up to any zoom), then its lines simplified to half
/// a pixel at each of `LEVEL_ZOOMS` (512 px tiles), each from the one before (a little more then: a quarter of a pixel
/// at the zoom before, and so on), a level left out where it does not halve the segments of the level kept before it.
/// Straight edges (no `lines`) have one level. The pieces as `pieces::build` cuts them, the edges' fractions along
/// their simplified lines
#[must_use]
pub fn levels(nodes: &[DVec2], edges: &[u32], lines: Option<&Lines>, origin: DVec2) -> Vec<Level> {
    let mut levels = vec![Level {
        pieces: pieces::build(nodes, edges, lines, origin),
        max_zoom: f64::INFINITY,
    }];
    let Some(lines) = lines else {
        return levels;
    };
    let edge_count = lines.start.len().saturating_sub(1);
    let segments = |points: usize, start: &[u32]| points - (0..edge_count).filter(|&e| start[e + 1] > start[e]).count();
    let mut kept = segments(lines.points.len(), lines.start);
    // The lines of the level before, each simplified from them
    let mut finer_start: Cow<[u32]> = Cow::Borrowed(lines.start);
    let mut finer_points: Cow<[DVec2]> = Cow::Borrowed(lines.points);
    let mut scratch = Scratch::default();

    for zoom in LEVEL_ZOOMS {
        let tolerance = 0.5 / (512.0 * 2f64.powf(zoom));
        let mut start = Vec::with_capacity(lines.start.len());
        let mut points = Vec::with_capacity(finer_points.len());

        for e in 0..edge_count {
            let first = finer_start[e] as usize;
            let end = finer_start[e + 1] as usize;

            start.push(points.len() as u32);
            if end >= first + 2 && end <= finer_points.len() {
                simplify_into(&finer_points[first..end], tolerance, &mut points, &mut scratch);
            }
        }
        start.push(points.len() as u32);

        let count = segments(points.len(), &start);

        if count as f64 <= kept as f64 * LEVEL_SHARE {
            let simplified = Lines {
                start: &start,
                points: &points,
            };

            levels.push(Level {
                pieces: pieces::build(nodes, edges, Some(&simplified), origin),
                max_zoom: zoom,
            });
            kept = count;
        }
        finer_start = Cow::Owned(start);
        finer_points = Cow::Owned(points);
    }

    levels
}

/// The level drawn at `zoom`: the coarsest that serves up to it
#[must_use]
pub fn level_at(levels: &[Level], zoom: f64) -> usize {
    levels.iter().rposition(|l| l.max_zoom >= zoom).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn styles_read_25_floats() {
        let mut f: Vec<f32> = (0..25).map(|i| i as f32).collect();
        let s = NetworkStyle::from_floats(&f).unwrap();

        assert_eq!(s.width, [[0.0, 1.0, 2.0, 3.0], [4.0, 5.0, 6.0, 7.0]]);
        assert_eq!(s.halo[1], [12.0, 13.0, 14.0, 15.0]);
        assert_eq!((s.max, s.contour, s.opacity, s.halo_opacity), (16.0, 17.0, 18.0, 19.0));
        assert_eq!(s.unreached, [20.0, 21.0, 22.0, 23.0]);
        assert_eq!(s.fade.to_bits(), 24f32.to_bits());
        f.pop();
        assert!(NetworkStyle::from_floats(&f).is_none());
    }

    #[test]
    fn edges_are_checked_before_any_upload() {
        assert!(check_edges(&[0, 1, 1, 2], 3).is_ok());
        assert!(check_edges(&[0, 1, 2], 3).is_err());
        assert!(check_edges(&[0, 3], 3).is_err());
        // An odd count past a full row of the texture (it used to panic)
        assert!(check_edges(&vec![0; 2 * 4096 + 1], 1).is_err());
    }

    #[test]
    fn costs_not_numbers_are_closed() {
        let c = clamp_costs(&[1.0, f32::NAN, f32::INFINITY, 2.0, 9.0], 2);

        assert_eq!(c, vec![1.0, CLOSED, CLOSED, 2.0]);
        assert_eq!(scales(Some(&[2.0]), 3), vec![2.0, 1.0, 1.0]);
        assert_eq!(scales(None, 0), vec![1.0]);
    }

    #[test]
    fn the_default_ramp_runs_green_to_red() {
        let r = default_ramp();

        assert_eq!(r.len(), 1024);
        assert_eq!(&r[..4], &[0, 168, 107, 255]);
        assert_eq!(&r[1020..], &[232, 56, 79, 255]);
    }

    #[test]
    fn simplified_lines_keep_their_ends_and_their_corners() {
        let line: Vec<DVec2> = [(0.0, 0.0), (1.0, 0.001), (2.0, 0.0), (2.0, 2.0)]
            .iter()
            .map(|&(x, y)| DVec2::new(x, y))
            .collect();

        assert_eq!(simplify(&line, 0.01), vec![line[0], line[2], line[3]]);
        assert_eq!(simplify(&line, 0.0001), line);
        assert_eq!(simplify(&line[..2], 1.0), line[..2]);
    }

    #[test]
    fn levels_simplify_winding_lines_only() {
        // One edge along a fine zigzag: thousands of points a few millimetres off its line
        let n = 2000;
        let points: Vec<DVec2> = (0..n)
            .map(|i| DVec2::new(0.5 + i as f64 * 1e-9, 0.5 + if i % 2 == 0 { 0.0 } else { 1e-11 }))
            .collect();
        let nodes = [points[0], points[n - 1]];
        let start = [0, n as u32];
        let lines = Lines {
            start: &start,
            points: &points,
        };
        let all = levels(&nodes, &[0, 1], Some(&lines), DVec2::splat(0.5));

        assert_eq!(
            all.len(),
            2,
            "the coarser levels save nothing over the first simplified one"
        );
        assert_eq!(all[0].pieces.pieces.len(), n - 1);
        assert!(all[1].pieces.pieces.len() < 10);
        assert_eq!(
            (level_at(&all, 15.0), level_at(&all, 13.0), level_at(&all, 5.0)),
            (0, 1, 1)
        );
        // Straight edges: one level
        assert_eq!(levels(&nodes, &[0, 1], None, DVec2::ZERO).len(), 1);
    }
}
