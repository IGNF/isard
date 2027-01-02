//! Polylines made ready for the GPU: cut into pieces sorted by square around an origin (`pieces`), the table of their
//! lines (feature and length of each), the heights of the pieces' ends for lines in space. The geometry of a line layer
//! (`line_layer`) and of a vector tile's lines (`isard_layers::vector_tiles::geometry`).

use super::pieces::{self, Lines, Piece};
use super::{bounds, points};
use glam::DVec2;

/// Polylines in Mercator: line `l` has the points `start[l] .. start[l + 1]` of `points` and belongs to `feature[l]`
pub struct Polylines<'a> {
    /// Interleaved x, y
    pub points: &'a [f64],
    /// Points of line `l`: `start[l] .. start[l + 1]` (counted in points)
    pub start: &'a [u32],
    /// Feature of each line
    pub feature: &'a [u32],
}

/// The pieces of polylines (`pieces`) around `origin`, `points` already read from `geometry.points`, and the table of
/// their lines (feature and length of each). Each line is an edge from its first point to its last, along its
/// points; `start` and `feature` as they come from the page, whatever their lengths and values
#[must_use]
pub fn build_lines(geometry: &Polylines, points: &[DVec2], origin: DVec2) -> (pieces::Pieces, Vec<f32>) {
    let (built, _, table) = lines_of(geometry, points, origin, false);

    (built, table)
}

/// The points of line `l` of `geometry` (`points` read from its coordinates), and where they start: none where its
/// bounds are off
fn line_points<'a>(geometry: &Polylines, points: &'a [DVec2], l: usize) -> (usize, &'a [DVec2]) {
    let end = (geometry.start[l + 1] as usize).min(points.len());
    let first = (geometry.start[l] as usize).min(end);

    (first, &points[first..end])
}

/// `build_lines`, and the bends of the pieces if `bent` (`pieces::build_bent`; empty otherwise)
#[must_use]
pub fn lines_of(
    geometry: &Polylines,
    points: &[DVec2],
    origin: DVec2,
    bent: bool,
) -> (pieces::Pieces, Vec<[f32; 2]>, Vec<f32>) {
    let count = geometry.start.len().saturating_sub(1).min(geometry.feature.len());
    let mut nodes = Vec::with_capacity(count * 2);
    let mut edges = Vec::with_capacity(count * 2);
    let mut table = Vec::with_capacity(count * 2);

    for l in 0..count {
        let (_, line) = line_points(geometry, points, l);
        let (a, b) = match line {
            [a, .., b] => (*a, *b),
            [a] => (*a, *a),
            [] => (DVec2::ZERO, DVec2::ZERO),
        };

        edges.extend([nodes.len() as u32, nodes.len() as u32 + 1]);
        nodes.extend([a, b]);

        let length: f64 = line.windows(2).map(|w| w[0].distance(w[1])).sum();

        table.extend([geometry.feature[l] as f32, length as f32]);
    }

    let lines = Lines {
        // No line: no entry either (`start` may be empty)
        start: geometry.start.get(..=count).unwrap_or_default(),
        points,
    };

    if bent {
        let (built, bends) = pieces::build_bent(&nodes, &edges, Some(&lines), origin);

        (built, bends, table)
    } else {
        (pieces::build(&nodes, &edges, Some(&lines), origin), Vec::new(), table)
    }
}

/// The heights of each piece's ends (`build_lines`'s pieces of `geometry`), metres: the height of its line at the
/// fraction of its length there, between the heights of the points around it (`heights`, one per point of
/// `geometry.points`, 0 where missing). Lines in space: a measure from a roof to the street, a flight path
#[must_use]
pub fn piece_heights(geometry: &Polylines, points: &[DVec2], built: &[Piece], heights: &[f64]) -> Vec<[f32; 2]> {
    let count = geometry.start.len().saturating_sub(1).min(geometry.feature.len());
    // Each line's points and its points' distances from its first, by line (edge)
    let lines: Vec<(usize, Vec<f64>)> = (0..count)
        .map(|l| {
            let (first, line) = line_points(geometry, points, l);
            let along = std::iter::once(0.0)
                .chain(line.windows(2).scan(0.0, |d, w| {
                    *d += w[0].distance(w[1]);

                    Some(*d)
                }))
                .collect();

            (first, along)
        })
        .collect();
    let height_at = |edge: u32, fraction: f32| -> f32 {
        let Some((first, along)) = lines.get(edge as usize) else {
            return 0.0;
        };
        let h = |i: usize| heights.get(first + i).copied().unwrap_or(0.0);
        let total = along.last().copied().unwrap_or(0.0);
        let distance = f64::from(fraction.clamp(0.0, 1.0)) * total;
        // The segment holding that distance: its last point not past it
        let i = along.partition_point(|&a| a <= distance).saturating_sub(1);

        match (along.get(i), along.get(i + 1)) {
            (Some(&a), Some(&b)) if b > a => (h(i) + (h(i + 1) - h(i)) * (distance - a) / (b - a)) as f32,
            _ => h(i) as f32,
        }
    };

    built
        .iter()
        .map(|p| [height_at(p.edge, p.fractions[0]), height_at(p.edge, p.fractions[1])])
        .collect()
}

/// A line layer's pieces (`pieces`), the table of their lines (feature and length of each), their origin, and the
/// heights of the pieces' ends if the points have some (`heights`, one per point; empty: on the ground). Each line is
/// an edge from its first point to its last, along its points; `start` and `feature` as they come from the page,
/// whatever their lengths and values
#[must_use]
pub fn line_layer(geometry: &Polylines, heights: &[f64]) -> (pieces::Pieces, Vec<f32>, DVec2, Option<Vec<[f32; 2]>>) {
    let points = points(geometry.points);
    let origin = bounds(&points).map_or(DVec2::ZERO, |(min, max)| (min + max) / 2.0);
    let (built, table) = build_lines(geometry, &points, origin);
    let lifted = (!heights.is_empty()).then(|| piece_heights(geometry, &points, &built.pieces, heights));

    (built, table, origin, lifted)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn malformed_lines_do_not_panic() {
        let points = [0.5, 0.5, 0.5001, 0.5, 0.5001, 0.5001, f64::INFINITY, 0.5];

        for (start, feature) in [
            (&[][..], &[][..]),
            (&[], &[1, 2]),
            (&[0], &[0]),
            (&[0, 3], &[]),
            (&[0, u32::MAX], &[0]),
            (&[u32::MAX, 0, 3], &[0, 1]),
            (&[3, 1, 4], &[0, 1]),
        ] {
            // With heights too: malformed starts read none past the points
            let (built, table, origin, heights) = line_layer(
                &Polylines {
                    points: &points,
                    start,
                    feature,
                },
                &[1.0, 2.0, 3.0],
            );

            assert_eq!(heights.map(|h| h.len()), Some(built.pieces.len()), "{start:?}");
            let lines = start.len().saturating_sub(1).min(feature.len());

            assert_eq!(table.len(), lines * 2, "{start:?}");
            assert!(origin.is_finite());
            assert!(
                built
                    .pieces
                    .iter()
                    .all(|q| q.from.iter().chain(&q.to).all(|v| v.is_finite()))
            );
            assert_eq!(built.start.len(), built.grid.len() + 1);
        }

        // A good line: its pieces, its feature and length
        let (built, table, _, heights) = line_layer(
            &Polylines {
                points: &points,
                start: &[0, 3],
                feature: &[7],
            },
            &[],
        );

        // No heights: on the ground
        assert!(heights.is_none());

        assert_ne!(built.pieces.len(), 0);
        assert_eq!(table[0], 7.0);
        assert!((f64::from(table[1]) - 0.0002).abs() < 1e-9);
    }

    #[test]
    fn pieces_take_the_heights_of_their_lines_along_them() {
        // A line from a roof at 60 m down to the street at 0, then along it at 0, cut by the grid into pieces: each
        // piece's ends at the height of the line where they lie
        let points = [0.5, 0.33, 0.5001, 0.33, 0.5002, 0.33];
        let geometry = Polylines {
            points: &points,
            start: &[0, 3],
            feature: &[0],
        };
        let mercator = crate::scene::points(&points);
        let (built, _) = build_lines(&geometry, &mercator, DVec2::new(0.5001, 0.33));
        let heights = piece_heights(&geometry, &mercator, &built.pieces, &[60.0, 0.0, 0.0]);

        assert!(heights.len() >= 2, "a piece at least on each side of the middle point");
        assert_eq!(heights.len(), built.pieces.len());
        for (p, [h0, h1]) in built.pieces.iter().zip(&heights) {
            let expected = |f: f32| if f < 0.5 { 60.0 * (1.0 - 2.0 * f) } else { 0.0 };

            assert!(
                (h0 - expected(p.fractions[0])).abs() < 1e-3,
                "{h0} at {}",
                p.fractions[0]
            );
            assert!(
                (h1 - expected(p.fractions[1])).abs() < 1e-3,
                "{h1} at {}",
                p.fractions[1]
            );
        }
        // Heights missing: 0
        assert!(
            piece_heights(&geometry, &mercator, &built.pieces, &[])
                .iter()
                .all(|h| *h == [0.0, 0.0])
        );
    }
}
