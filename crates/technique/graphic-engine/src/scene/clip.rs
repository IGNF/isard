//! Rings and lines cut to a box: what of a polygon or a line lies in a tile (a vector tile's features, a raster's
//! mask). The SDK keeps a TypeScript copy (`cartography/clip.ts`) for its jobs not ported yet: the vector tiles of a
//! source in another grid (`cartography/regrid.ts`, the `layers::xyz` slice) and the labels along lines
//! (`cartography/worker/labels.ts`, the labels slice); it goes with them.

use glam::DVec2;

/// A ring cut to the box from `min` to `max` (Sutherland–Hodgman, one side after another: west, east, north, south),
/// unclosed: what the ring covers of the box, even where it is not convex (edges along the sides then cancel out);
/// empty when nothing of it is inside. A crossing lands exactly on its side, whatever the rounding. Each side keeps the
/// ring's order from its first point: a point inside, then the crossing of the edge from it to the next
#[must_use]
pub fn clip_ring(ring: Vec<DVec2>, min: DVec2, max: DVec2) -> Vec<DVec2> {
    let mut points = ring;

    for (axis, at, side) in [(0, min.x, -1.0), (0, max.x, 1.0), (1, min.y, -1.0), (1, max.y, 1.0)] {
        if points.is_empty() {
            break;
        }
        points = clip_side(&points, axis, at, side);
    }

    points
}

/// A ring cut to one side of a box: the line where coordinate `axis` is `at`, the box on the side `side` points away
/// from (1: below it, -1: above it). The side tested by a sign and the crossing built on the line: the clip a raster's
/// mask runs on every tile it crosses stays fast
fn clip_side(points: &[DVec2], axis: usize, at: f64, side: f64) -> Vec<DVec2> {
    let other = 1 - axis;
    let inside = |p: DVec2| (at - p[axis]) * side >= 0.0;
    let crossing = |a: DVec2, b: DVec2| {
        let t = (at - a[axis]) / (b[axis] - a[axis]);
        let mut p = DVec2::splat(at);

        p[other] = a[other] + (b[other] - a[other]) * t;
        p
    };
    let Some(&last) = points.last() else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(points.len() + 4);
    let mut previous = last;

    for &p in points {
        match (inside(previous), inside(p)) {
            (true, true) => out.push(p),
            (true, false) => out.push(crossing(previous, p)),
            (false, true) => out.extend([crossing(previous, p), p]),
            (false, false) => {}
        }
        previous = p;
    }
    // Begun with the crossing of the edge from the last point to the first, if it crosses: put last, the ring then
    // starting from its first point
    if points.first().is_some_and(|&first| inside(first) != inside(last)) {
        out.rotate_left(1);
    }

    out
}

/// A line cut to the box from `min` to `max` (Liang–Barsky, segment by segment): each run of it inside, two points at
/// least, given to `run` in its order (the same buffer each time: copy what is kept)
pub fn clip_line(line: &[DVec2], min: DVec2, max: DVec2, mut run: impl FnMut(&[DVec2])) {
    let mut points: Vec<DVec2> = Vec::new();
    let mut end = |points: &mut Vec<DVec2>| {
        if points.len() >= 2 {
            run(points);
        }
        points.clear();
    };

    for segment in line.windows(2) {
        let (a, b) = (segment[0], segment[1]);
        let d = b - a;
        let (mut t0, mut t1) = (0.0_f64, 1.0_f64);

        // Each side: how the segment heads towards it (`p`) and how far inside its start is (`q`)
        for (p, q) in [
            (-d.x, a.x - min.x),
            (d.x, max.x - a.x),
            (-d.y, a.y - min.y),
            (d.y, max.y - a.y),
        ] {
            if p == 0.0 {
                // Parallel to the side: outside whole, or not cut by it
                if q < 0.0 {
                    t1 = -1.0;
                }
            } else if p < 0.0 {
                t0 = t0.max(q / p);
            } else {
                t1 = t1.min(q / p);
            }
        }
        if t0 > t1 {
            end(&mut points);
            continue;
        }
        if points.is_empty() || t0 > 0.0 {
            end(&mut points);
            points.push(a + d * t0);
        }
        points.push(a + d * t1);
        if t1 < 1.0 {
            end(&mut points);
        }
    }
    end(&mut points);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(lo: f64, hi: f64) -> Vec<DVec2> {
        vec![
            DVec2::new(lo, lo),
            DVec2::new(hi, lo),
            DVec2::new(hi, hi),
            DVec2::new(lo, hi),
        ]
    }

    #[test]
    fn a_ring_across_the_box_keeps_its_part_inside_from_its_first_point() {
        let cut = clip_ring(square(-10.0, 10.0), DVec2::ZERO, DVec2::splat(100.0));

        // Its quarter inside, each side cut from the first point it was given
        assert_eq!(
            cut,
            vec![
                DVec2::new(10.0, 0.0),
                DVec2::new(10.0, 10.0),
                DVec2::new(0.0, 10.0),
                DVec2::new(0.0, 0.0)
            ]
        );
    }

    #[test]
    fn a_ring_outside_gives_nothing_and_one_inside_itself() {
        assert_eq!(
            clip_ring(square(200.0, 300.0), DVec2::ZERO, DVec2::splat(100.0)),
            Vec::<DVec2>::new()
        );
        assert_eq!(
            clip_ring(square(10.0, 20.0), DVec2::ZERO, DVec2::splat(100.0)),
            square(10.0, 20.0)
        );
        assert_eq!(clip_ring(Vec::new(), DVec2::ZERO, DVec2::ONE), Vec::<DVec2>::new());
    }

    /// The runs of a line cut to [0, 100]
    fn runs(line: &[DVec2]) -> Vec<Vec<DVec2>> {
        let mut out = Vec::new();

        clip_line(line, DVec2::ZERO, DVec2::splat(100.0), |run| out.push(run.to_vec()));

        out
    }

    #[test]
    fn a_line_crossing_the_box_twice_gives_two_runs() {
        // In, out across the east side, back in
        let line = [
            DVec2::new(50.0, 50.0),
            DVec2::new(150.0, 50.0),
            DVec2::new(150.0, 60.0),
            DVec2::new(50.0, 60.0),
        ];

        assert_eq!(
            runs(&line),
            vec![
                vec![DVec2::new(50.0, 50.0), DVec2::new(100.0, 50.0)],
                vec![DVec2::new(100.0, 60.0), DVec2::new(50.0, 60.0)]
            ]
        );
    }

    #[test]
    fn a_line_along_a_side_is_kept_and_one_outside_dropped() {
        let along = [DVec2::new(0.0, 10.0), DVec2::new(0.0, 20.0)];

        assert_eq!(runs(&along), vec![along.to_vec()]);
        assert_eq!(
            runs(&[DVec2::new(-5.0, 10.0), DVec2::new(-5.0, 20.0)]),
            Vec::<Vec<DVec2>>::new()
        );
        assert_eq!(runs(&[DVec2::new(5.0, 10.0)]), Vec::<Vec<DVec2>>::new());
    }
}
