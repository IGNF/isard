//! Lines simplified (Douglas–Peucker): the points dropped that lie within a tolerance of the points kept around them,
//! measured to the segment between them (a vector tile's lines) or to the line through them (a network's levels). A
//! sequence of photos every few metres drawn as many pieces under a pixel, each as wide as the line, would cover a
//! pixel ten times over; a network's lines are drawn at each zoom with the points that show.

use glam::DVec2;

/// What `simplify_into` reuses from line to line (millions of short lines): whether each point is kept, the ranges
/// still to split
#[derive(Default)]
pub struct Scratch {
    keep: Vec<bool>,
    stack: Vec<(usize, usize)>,
}

/// How far a point lies from the points kept around it
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Distance {
    /// From the segment between them: a point past a segment's end, where a line turns back, is kept (the vector
    /// tiles' lines, as the SDK's TypeScript cut measured them)
    ToSegment,
    /// From the line through them (a network's levels of detail)
    ToLine,
}

/// A line's points kept farther than `tolerance` (`distance`) from the points kept around them, its ends always,
/// pushed onto `out`
pub fn simplify_into(
    points: &[DVec2],
    tolerance: f64,
    distance: Distance,
    out: &mut Vec<DVec2>,
    scratch: &mut Scratch,
) {
    match distance {
        // Compared squared: no square root a point
        Distance::ToSegment => simplify_by(points, tolerance * tolerance, out, scratch, |d| {
            let length = d.x * d.x + d.y * d.y;

            move |v: DVec2| {
                // Where the point projects along the segment, held to it: `clamp`'s checks cost a network's levels
                // 3 % more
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

                ox * ox + oy * oy
            }
        }),
        Distance::ToLine => simplify_by(points, tolerance, out, scratch, |chord| {
            let length = chord.length();

            move |v: DVec2| {
                if length > 0.0 {
                    (v.perp_dot(chord) / length).abs()
                } else {
                    v.length()
                }
            }
        }),
    }
}

/// `simplify_into`, a point kept when `measure` (made for the chord from a kept point to the next) gives more than
/// `threshold` for it, the farthest first
fn simplify_by<M: Fn(DVec2) -> f64>(
    points: &[DVec2],
    threshold: f64,
    out: &mut Vec<DVec2>,
    scratch: &mut Scratch,
    measure: impl Fn(DVec2) -> M,
) {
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
        let off = measure(points[b] - pa);
        // The point between them farthest from the chord a–b, if past the threshold
        let mut far = None;
        let mut farthest = threshold;

        for (i, &p) in points.iter().enumerate().take(b).skip(a + 1) {
            let distance = off(p - pa);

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

        simplify_into(
            points,
            tolerance,
            Distance::ToSegment,
            &mut out,
            &mut Scratch::default(),
        );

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

        // From the line through its ends: dropped (a network's levels)
        let mut out = Vec::new();

        simplify_into(&line, 1.0, Distance::ToLine, &mut out, &mut Scratch::default());
        assert_eq!(out, [line[0], line[2]]);
    }
}
