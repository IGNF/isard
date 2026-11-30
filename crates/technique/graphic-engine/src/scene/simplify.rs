//! Lines simplified (Douglas–Peucker): the points dropped that lie within a tolerance of the segment between the
//! points kept around them. A sequence of photos every few metres drawn as many pieces under a pixel, each as wide as
//! the line, would cover a pixel ten times over; a network's lines are drawn at each zoom with the points that show.

use glam::DVec2;

/// What `simplify_into` reuses from line to line (millions of short lines): whether each point is kept, the ranges
/// still to split
#[derive(Default)]
pub struct Scratch {
    keep: Vec<bool>,
    stack: Vec<(usize, usize)>,
}

/// A line's points kept farther than `tolerance` from the segment between the points kept around them, its ends always,
/// pushed onto `out`
pub fn simplify_into(points: &[DVec2], tolerance: f64, out: &mut Vec<DVec2>, scratch: &mut Scratch) {
    if points.len() <= 2 {
        out.extend_from_slice(points);
        return;
    }

    let Scratch { keep, stack } = scratch;
    // Distances compared squared: no square root a point
    let square = tolerance * tolerance;

    keep.clear();
    keep.resize(points.len(), false);
    keep[0] = true;
    keep[points.len() - 1] = true;
    stack.push((0, points.len() - 1));
    while let Some((a, b)) = stack.pop() {
        let pa = points[a];
        let d = points[b] - pa;
        let length = d.x * d.x + d.y * d.y;
        // The point between them farthest from the segment a–b (from `pa` if they are the same point), if past the
        // tolerance
        let mut far = None;
        let mut farthest = square;

        for (i, &p) in points.iter().enumerate().take(b).skip(a + 1) {
            let v = p - pa;
            // Where the point projects along the segment, held to it: `clamp`'s checks cost a network's levels 3 % more
            #[expect(
                clippy::manual_clamp,
                reason = "the same numbers as clamp, without its checks, in the hot loop"
            )]
            let t = if length > 0.0 {
                ((v.x * d.x + v.y * d.y) / length).min(1.0).max(0.0)
            } else {
                0.0
            };
            let (ox, oy) = (v.x - t * d.x, v.y - t * d.y);
            let distance = ox * ox + oy * oy;

            if distance > farthest {
                far = Some(i);
                farthest = distance;
            }
        }
        if let Some(far) = far {
            keep[far] = true;
            stack.push((a, far));
            stack.push((far, b));
        }
    }
    out.extend(points.iter().zip(keep.iter()).filter_map(|(p, &k)| k.then_some(*p)));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn simplify(points: &[DVec2], tolerance: f64) -> Vec<DVec2> {
        let mut out = Vec::new();

        simplify_into(points, tolerance, &mut out, &mut Scratch::default());

        out
    }

    #[test]
    fn simplified_lines_keep_their_ends_and_their_corners() {
        let line = [
            DVec2::new(0.0, 0.0),
            DVec2::new(1.0, 0.001),
            DVec2::new(2.0, 0.0),
            DVec2::new(2.0, 2.0),
        ];

        assert_eq!(simplify(&line, 0.01), vec![line[0], line[2], line[3]]);
        assert_eq!(simplify(&line, 0.0001), line);
        assert_eq!(simplify(&line[..2], 1.0), line[..2]);
    }

    #[test]
    fn a_photo_every_metre_along_a_street_is_dropped_its_corner_kept() {
        let points =
            |xy: &[f64]| -> Vec<DVec2> { xy.as_chunks::<2>().0.iter().map(|&[x, y]| DVec2::new(x, y)).collect() };
        let street = points(&[
            0.0, 0.0, 1.0, 0.0, 2.0, 0.5, 3.0, 0.0, 4.0, 0.0, 4.0, 1.0, 4.0, 2.0, 4.0, 3.0,
        ]);

        assert_eq!(simplify(&street, 2.0), points(&[0.0, 0.0, 4.0, 0.0, 4.0, 3.0]));
        // A bend wider than the tolerance stays
        let bend = points(&[0.0, 0.0, 5.0, 5.0, 10.0, 0.0]);

        assert_eq!(simplify(&bend, 2.0), bend);
    }

    #[test]
    fn a_point_beyond_the_segment_s_end_is_kept() {
        // A line turning back on itself: its far point lies on the line through its ends, far from their segment
        let line = [DVec2::new(0.0, 0.0), DVec2::new(10.0, 0.0), DVec2::new(5.0, 0.0)];

        assert_eq!(simplify(&line, 1.0), line);
    }
}
