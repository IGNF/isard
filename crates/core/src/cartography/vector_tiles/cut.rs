//! A source tile's polygons cut to the tile drawn, as the browser's basemap workers cut theirs (the SDK's
//! `cartography/clip.ts` and `decoding/basemap/geometry.ts`): in the units of a tile `d` levels deeper than the
//! source's (overzoom, as `MapLibre` does past the source's deepest level), each ring cut to the tile's square
//! (Sutherland–Hodgman), a polygon lying across the tile's edge keeping its part along the edge.

use glam::DVec2;

/// A part's points in the units of the tile `d` levels deeper at column and row `offset` among the `2^d × 2^d` the
/// source tile holds; None if none of it lies in that tile (its points' bounds outside it or along its edge)
#[must_use]
pub fn overzoomed(part: &[[i32; 2]], extent: f64, d: u32, offset: (u32, u32)) -> Option<Vec<DVec2>> {
    let scale = f64::from(1u32 << d.min(24));
    let origin = DVec2::new(f64::from(offset.0), f64::from(offset.1)) * extent;
    let points: Vec<DVec2> = part
        .iter()
        .map(|&[x, y]| DVec2::new(f64::from(x), f64::from(y)) * scale - origin)
        .collect();
    let (min, max) = points
        .iter()
        .fold((DVec2::INFINITY, DVec2::NEG_INFINITY), |(lo, hi), &p| {
            (lo.min(p), hi.max(p))
        });

    (max.x > 0.0 && max.y > 0.0 && min.x < extent && min.y < extent).then_some(points)
}

/// Twice a ring's signed area in tile units (y down): positive for a ring turning clockwise on screen, an outline;
/// negative for a hole
#[must_use]
pub fn signed_area(ring: &[DVec2]) -> f64 {
    (0..ring.len())
        .map(|i| {
            let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);

            a.x * b.y - b.x * a.y
        })
        .sum()
}

/// An edge of a square: the axis it bounds, its value, whether a coordinate is on its inner side
type Edge = (usize, f64, fn(f64, f64) -> bool);

/// A ring cut to the square [0, `extent`], unclosed: empty when nothing of it is inside
#[must_use]
pub fn clip_ring(ring: &[DVec2], extent: f64) -> Vec<DVec2> {
    // Each edge of the square: the axis it bounds, its value, which side is inside
    let edges: [Edge; 4] = [
        (0, 0.0, |v, b| v >= b),
        (0, extent, |v, b| v <= b),
        (1, 0.0, |v, b| v >= b),
        (1, extent, |v, b| v <= b),
    ];

    edges.iter().fold(ring.to_vec(), |points, &(axis, bound, inside)| {
        if points.is_empty() {
            return points;
        }

        let mut out = Vec::with_capacity(points.len() + 4);

        for (i, &a) in points.iter().enumerate() {
            let b = points[(i + 1) % points.len()];
            let (va, vb) = (a[axis], b[axis]);

            if inside(va, bound) {
                out.push(a);
            }
            if inside(va, bound) != inside(vb, bound) {
                let t = (bound - va) / (vb - va);
                let crossing = a + (b - a) * t;

                // Exactly on the edge, whatever the rounding
                out.push(if axis == 0 {
                    DVec2::new(bound, crossing.y)
                } else {
                    DVec2::new(crossing.x, bound)
                });
            }
        }

        out
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ring(points: &[[f64; 2]]) -> Vec<DVec2> {
        points.iter().map(|&[x, y]| DVec2::new(x, y)).collect()
    }

    #[test]
    fn a_ring_across_the_edge_keeps_its_part_inside() {
        // A square from -10 to 10: its quarter inside [0, 100]
        let clipped = clip_ring(
            &ring(&[[-10.0, -10.0], [10.0, -10.0], [10.0, 10.0], [-10.0, 10.0]]),
            100.0,
        );
        let area = signed_area(&clipped) / 2.0;

        assert!((area - 100.0).abs() < 1e-9, "{clipped:?}");
        assert!(clipped.iter().all(|p| p.x >= 0.0 && p.y >= 0.0));
    }

    #[test]
    fn a_ring_outside_is_empty_and_one_inside_unchanged() {
        assert_eq!(
            clip_ring(&ring(&[[200.0, 0.0], [300.0, 0.0], [300.0, 50.0]]), 100.0),
            []
        );

        let inside = ring(&[[10.0, 10.0], [20.0, 10.0], [20.0, 20.0]]);

        assert_eq!(clip_ring(&inside, 100.0), inside);
    }

    #[test]
    fn outlines_turn_clockwise_on_screen() {
        // y down: right, then down, then left is clockwise on screen
        assert!(signed_area(&ring(&[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]])) > 0.0);
        assert!(signed_area(&ring(&[[0.0, 0.0], [0.0, 10.0], [10.0, 10.0], [10.0, 0.0]])) < 0.0);
    }

    #[test]
    fn overzoom_scales_to_the_deeper_tile_and_drops_what_is_outside() {
        // One level deeper, the south-east quarter: (3000, 3000) of 4096 lands at (1904, 1904)
        let part = [[3000, 3000], [3100, 3000], [3100, 3100]];
        let points = overzoomed(&part, 4096.0, 1, (1, 1)).expect("in the south-east quarter");

        assert_eq!(points[0], DVec2::new(1904.0, 1904.0));
        assert!(overzoomed(&part, 4096.0, 1, (0, 0)).is_none());
    }
}
