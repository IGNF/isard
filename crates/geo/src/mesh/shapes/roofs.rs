//! Roofs over the blocks: a roof is the lower envelope of planes rising from its outline's edges into the building
//! (each edge's face is where its plane lies lowest), which gives hipped and pyramidal roofs exactly; a gabled roof
//! keeps the planes of the long edges only, the short ones closed by gable walls; a mansard caps steep planes with a
//! flat top. Over a convex outline the envelope's faces are convex polygons, each the outline cut by half-planes; a
//! nearly convex one (a porch, a notch: nine tenths of its convex hull) takes its hull's roof, a concave one or a
//! courtyard keeps a flat roof.

use glam::{DVec2, DVec3};

/// The shape of a roof (OpenStreetMap's `roof:shape`, those drawn: the page reads the others as the nearest of them)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoofShape {
    /// Flat, at the building's height
    Flat,
    /// A slope from every edge, ridges where they meet
    Hipped,
    /// Slopes from the long edges, gable walls along the short ones
    Gabled,
    /// A slope from every edge up to one top (a hipped roof over a square)
    Pyramidal,
    /// Steep slopes from every edge capped by a flat top
    Mansard,
}

impl RoofShape {
    /// Its number among the polygons' roofs (`RoofShape::from_number`): 0 is none given
    #[must_use]
    pub fn number(self) -> u8 {
        match self {
            Self::Flat => 1,
            Self::Hipped => 2,
            Self::Gabled => 3,
            Self::Pyramidal => 4,
            Self::Mansard => 5,
        }
    }

    /// The shape of a number (`RoofShape::number`); none for 0 or another
    #[must_use]
    pub fn from_number(n: u8) -> Option<Self> {
        Some(match n {
            1 => Self::Flat,
            2 => Self::Hipped,
            3 => Self::Gabled,
            4 => Self::Pyramidal,
            5 => Self::Mansard,
            _ => return None,
        })
    }
}

/// A face of a roof (a slope, a flat top or a gable wall): its points (Mercator) with their depth under the roof's top
/// (metres), and its normal (x east, y south, z up)
#[derive(Clone, Debug, PartialEq)]
pub struct RoofFace {
    /// Its points, in order round the face
    pub points: Vec<(DVec2, f64)>,
    /// Unit normal, turned up for a slope or out for a gable wall
    pub normal: DVec3,
}

/// A roof: its slopes (and flat top), its gable walls, and how high its top stands over its foot (metres)
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Roof {
    /// Slopes and flat tops
    pub faces: Vec<RoofFace>,
    /// Gable walls, standing on the walls' top
    pub gables: Vec<RoofFace>,
    /// Height of its top over its foot (metres)
    pub peak: f64,
}

/// Slopes of the roofs (rise over run): hipped and pyramidal 30°, gabled 35°, a mansard's 70° up to its flat top
const HIPPED_SLOPE: f64 = 0.577;
const GABLED_SLOPE: f64 = 0.7;
const MANSARD_SLOPE: f64 = 2.75;
/// Height of a mansard's slopes, under its flat top (metres)
const MANSARD_HEIGHT: f64 = 3.5;

/// A roof's generated shape over an outline of no `roof:shape` (`metres`: metres per Mercator unit there): over a
/// convex outline, a small building's hipped roof (gabled if it is long), a middling one's mansard; flat otherwise
#[must_use]
pub fn generated(ring: &[DVec2], metres: f64) -> RoofShape {
    let Some(outline) = convex_enough(ring) else {
        return RoofShape::Flat;
    };
    let area = signed_area(&outline).abs() * metres * metres;
    let (_, aspect) = long_axis(&outline);

    if area < 450.0 {
        if aspect >= 1.4 {
            RoofShape::Gabled
        } else {
            RoofShape::Hipped
        }
    } else if area < 3000.0 {
        RoofShape::Mansard
    } else {
        RoofShape::Flat
    }
}

/// The roof of `shape` over an outer ring (Mercator, closing point optional; `metres`: metres per Mercator unit
/// there), `height` metres high if given (else as its slopes make it); none for a flat roof or an outline it cannot
/// be built over (concave, degenerate)
#[must_use]
pub fn roof(ring: &[DVec2], shape: RoofShape, metres: f64, height: Option<f64>) -> Option<Roof> {
    if shape == RoofShape::Flat || metres.is_nan() || metres <= 0.0 {
        return None;
    }

    let outline = convex_enough(ring)?;
    let center = outline.iter().sum::<DVec2>() / outline.len() as f64;
    // In metres around the center: the slopes' run in metres
    let local: Vec<DVec2> = outline.iter().map(|&p| (p - center) * metres).collect();
    let n = local.len();
    let (axis, _) = long_axis(&local);
    let edge = |i: usize| (local[i], local[(i + 1) % n]);
    // The planes z = a·q + b: one per sloped edge (rising into the outline, on the left of a counterclockwise ring),
    // a mansard's flat top
    let mut planes: Vec<(DVec2, f64)> = Vec::new();
    let mut sloped = vec![false; n];

    for (i, s) in sloped.iter_mut().enumerate() {
        let (a, b) = edge(i);
        let d = (b - a).normalize();
        let slope = match shape {
            RoofShape::Gabled if d.dot(axis).abs() < std::f64::consts::FRAC_1_SQRT_2 => continue,
            RoofShape::Gabled => GABLED_SLOPE,
            RoofShape::Mansard => MANSARD_SLOPE,
            _ => HIPPED_SLOPE,
        };
        let inward = DVec2::new(-d.y, d.x);

        *s = true;
        planes.push((inward * slope, -inward.dot(a) * slope));
    }
    if shape == RoofShape::Mansard {
        planes.push((DVec2::ZERO, MANSARD_HEIGHT));
    }
    if planes.len() < 2 {
        return None;
    }

    // Each plane's face: the outline where it lies under every other plane
    let mut faces: Vec<(Vec<DVec2>, Plane)> = Vec::with_capacity(planes.len());

    'planes: for (k, &plane) in planes.iter().enumerate() {
        let mut face = local.clone();

        for (j, other) in planes.iter().enumerate() {
            if j != k {
                face = clip(&face, plane.0 - other.0, plane.1 - other.1);
                if face.len() < 3 {
                    continue 'planes;
                }
            }
        }

        let face = distinct(face);

        if face.len() >= 3 && signed_area(&face) > 1e-6 {
            faces.push((face, plane));
        }
    }

    let mut peak: f64 = 0.0;

    for (face, plane) in &faces {
        for &q in face {
            peak = peak.max(height_on(*plane, q));
        }
    }
    if peak.is_nan() || peak <= 1e-6 {
        return None;
    }

    let scale = height.filter(|h| h.is_finite() && *h > 0.0).map_or(1.0, |h| h / peak);
    // A point of the roof: back in Mercator, its depth under the top in metres
    let point = |q: DVec2, h: f64| (center + q / metres, (peak - h) * scale);
    let mut roof_faces = Vec::with_capacity(faces.len());

    for (face, plane) in &faces {
        roof_faces.push(RoofFace {
            points: face.iter().map(|&q| point(q, height_on(*plane, q))).collect(),
            normal: DVec3::new(-plane.0.x, -plane.0.y, 1.0).normalize(),
        });
    }

    // A gable wall over each edge without a slope: the roof's points on the edge, from end to end
    let mut gables = Vec::new();

    for i in (0..n).filter(|&i| !sloped[i]) {
        let (a, b) = edge(i);
        let d = (b - a).normalize();
        let mut profile: Vec<(f64, DVec2, f64)> = Vec::new();

        for (face, plane) in &faces {
            for &q in face {
                if (q - a).perp_dot(d).abs() < 1e-6 {
                    profile.push(((q - a).dot(d), q, height_on(*plane, q)));
                }
            }
        }
        // A handful of points: sorted in place (the standard sort would weigh on the WebAssembly modules)
        for k in 1..profile.len() {
            let mut j = k;

            while j > 0 && profile[j - 1].0 > profile[j].0 {
                profile.swap(j - 1, j);
                j -= 1;
            }
        }
        profile.dedup_by(|x, y| (x.0 - y.0).abs() < 1e-6);
        if profile.len() >= 3 {
            gables.push(RoofFace {
                points: profile.iter().map(|&(_, q, h)| point(q, h)).collect(),
                normal: DVec3::new(d.y, -d.x, 0.0),
            });
        }
    }

    Some(Roof {
        faces: roof_faces,
        gables,
        peak: peak * scale,
    })
}

/// A plane of a roof, its height `a·q + b` over the walls' top at `q` (metres around the outline's center)
type Plane = (DVec2, f64);

/// The height of a plane at a point
fn height_on((a, b): Plane, q: DVec2) -> f64 {
    a.dot(q) + b
}

/// A ring as a convex counterclockwise outline (y down: counterclockwise on the map), its closing point, repeated points
/// and those where it turns by less than some 6° dropped (a tile's outlines are rounded to its grid: a straight wall
/// zigzags a little); none if it is concave past that or degenerate
fn convex(ring: &[DVec2]) -> Option<Vec<DVec2>> {
    let mut points: Vec<DVec2> = ring.iter().copied().filter(|p| p.is_finite()).collect();

    if points.len() > 1 && points.first() == points.last() {
        points.pop();
    }
    points.dedup();

    // The sine of the turn at each point; the nearly straight ones dropped
    let turn = |points: &[DVec2], i: usize| {
        let n = points.len();
        let (a, b) = (points[i] - points[(i + n - 1) % n], points[(i + 1) % n] - points[i]);

        a.perp_dot(b) / (a.length() * b.length()).max(f64::MIN_POSITIVE)
    };
    let kept: Vec<DVec2> = (0..points.len())
        .filter(|&i| turn(&points, i).abs() > 0.1)
        .map(|i| points[i])
        .collect();

    if kept.len() < 3 {
        return None;
    }

    // Convex: every turn the same way as the ring
    let sign = signed_area(&kept).signum();

    for i in 0..kept.len() {
        if turn(&kept, i) * sign <= 0.0 {
            return None;
        }
    }

    Some(if sign > 0.0 {
        kept
    } else {
        kept.into_iter().rev().collect()
    })
}

/// A ring's convex outline (`convex`), or its convex hull if it covers nine tenths of it (a porch, a notch); none
/// otherwise
fn convex_enough(ring: &[DVec2]) -> Option<Vec<DVec2>> {
    if let Some(outline) = convex(ring) {
        return Some(outline);
    }

    let hull = hull(ring);

    (hull.len() >= 3 && signed_area(ring).abs() >= 0.9 * signed_area(&hull).abs()).then_some(hull)
}

/// The convex hull of points, counterclockwise (gift wrapping: a handful of points, no sort)
fn hull(points: &[DVec2]) -> Vec<DVec2> {
    let points: Vec<DVec2> = points.iter().copied().filter(|p| p.is_finite()).collect();
    let Some(&start) = points
        .iter()
        .min_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)))
    else {
        return Vec::new();
    };
    let mut out = vec![start];

    loop {
        let from = out[out.len() - 1];
        // The point every other lies to the left of, seen from the last one (the farthest of those in line)
        let mut next = points[0];

        for &p in &points {
            let turn = (next - from).perp_dot(p - from);

            if next == from || turn < 0.0 || (turn == 0.0 && from.distance(p) > from.distance(next)) {
                next = p;
            }
        }
        if next == start || out.len() > points.len() {
            break;
        }
        out.push(next);
    }

    out
}

/// The signed area of a ring (positive counterclockwise, x right and y up)
fn signed_area(ring: &[DVec2]) -> f64 {
    let n = ring.len();

    (0..n).map(|i| ring[i].perp_dot(ring[(i + 1) % n])).sum::<f64>() / 2.0
}

/// The direction of a ring's longest side as its smallest bounding rectangle over its edges' directions has it, and
/// that rectangle's length over its width
fn long_axis(ring: &[DVec2]) -> (DVec2, f64) {
    let n = ring.len();
    let mut best = (f64::INFINITY, DVec2::X, 1.0);

    for i in 0..n {
        let d = ring[(i + 1) % n] - ring[i];

        if d.length_squared() <= 0.0 {
            continue;
        }

        let d = d.normalize();
        let across = DVec2::new(-d.y, d.x);
        let (mut lo, mut hi) = (DVec2::INFINITY, DVec2::NEG_INFINITY);

        for p in ring {
            let at = DVec2::new(p.dot(d), p.dot(across));

            lo = lo.min(at);
            hi = hi.max(at);
        }

        let span = hi - lo;

        if span.x * span.y < best.0 {
            let axis = if span.x >= span.y { d } else { across };

            best = (
                span.x * span.y,
                axis,
                span.max_element() / span.min_element().max(1e-12),
            );
        }
    }

    (best.1, best.2)
}

/// A polygon's points without those that repeat the one before (the cuts through a roof's top all pass there), the
/// last against the first too (a millimetre apart: the outline in metres)
fn distinct(mut polygon: Vec<DVec2>) -> Vec<DVec2> {
    polygon.dedup_by(|q, p| q.distance(*p) < 1e-3);
    while polygon.len() > 1 && polygon[0].distance(polygon[polygon.len() - 1]) < 1e-3 {
        polygon.pop();
    }

    polygon
}

/// A convex polygon cut to the half-plane where `a·q + b` is at most 0 (Sutherland–Hodgman)
fn clip(polygon: &[DVec2], a: DVec2, b: f64) -> Vec<DVec2> {
    let n = polygon.len();
    let value = |q: DVec2| a.dot(q) + b;
    let mut out = Vec::with_capacity(n + 1);

    for i in 0..n {
        let (p, q) = (polygon[i], polygon[(i + 1) % n]);
        let (vp, vq) = (value(p), value(q));

        if vp <= 0.0 {
            out.push(p);
        }
        if (vp < 0.0) != (vq < 0.0) && (vp - vq).abs() > 0.0 {
            out.push(p + (q - p) * (vp / (vp - vq)));
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A rectangle of `w` × `h` metres at the origin, one metre a Mercator unit
    fn rectangle(w: f64, h: f64) -> Vec<DVec2> {
        vec![
            DVec2::new(0.0, 0.0),
            DVec2::new(w, 0.0),
            DVec2::new(w, h),
            DVec2::new(0.0, h),
        ]
    }

    #[test]
    fn a_square_s_hipped_roof_is_a_pyramid() {
        let roof = roof(&rectangle(10.0, 10.0), RoofShape::Hipped, 1.0, None).expect("a roof");

        assert_eq!(roof.faces.len(), 4);
        assert_eq!(roof.gables.len(), 0);
        // 30° from 5 metres in
        assert!((roof.peak - 5.0 * HIPPED_SLOPE).abs() < 1e-9);
        // Each face a triangle up to the top at the center, its corners on the walls' top
        for face in &roof.faces {
            assert_eq!(face.points.len(), 3);
            assert!(
                face.points
                    .iter()
                    .any(|&(p, down)| p.distance(DVec2::splat(5.0)) < 1e-9 && down.abs() < 1e-9)
            );
            assert!(face.normal.z > 0.8);
        }
    }

    #[test]
    fn a_long_gabled_roof_has_a_ridge_and_two_gables() {
        let roof = roof(&rectangle(20.0, 8.0), RoofShape::Gabled, 1.0, None).expect("a roof");

        assert_eq!((roof.faces.len(), roof.gables.len()), (2, 2));
        assert!((roof.peak - 4.0 * GABLED_SLOPE).abs() < 1e-9);
        // Each gable: its two corners on the walls' top, the ridge's end between them
        for gable in &roof.gables {
            assert_eq!(gable.points.len(), 3);
            assert!(gable.normal.z.abs() < 1e-12);
            let on_walls = gable.points.iter().filter(|&&(_, d)| (d - roof.peak).abs() < 1e-9);

            assert_eq!(on_walls.count(), 2);
        }
    }

    #[test]
    fn a_mansard_caps_its_steep_slopes_with_a_flat_top() {
        let roof = roof(&rectangle(30.0, 20.0), RoofShape::Mansard, 1.0, None).expect("a roof");

        assert_eq!(roof.faces.len(), 5);
        assert!((roof.peak - MANSARD_HEIGHT).abs() < 1e-9);
        assert!(
            roof.faces
                .iter()
                .any(|f| f.normal.z > 0.999 && f.points.iter().all(|&(_, d)| d.abs() < 1e-9))
        );
    }

    #[test]
    fn a_roof_takes_the_height_given_and_skips_what_it_cannot_cover() {
        let high = roof(&rectangle(10.0, 10.0), RoofShape::Pyramidal, 1.0, Some(6.0)).expect("a roof");

        assert!((high.peak - 6.0).abs() < 1e-9);
        // Concave (an L), flat, degenerate: none
        let l = [
            DVec2::new(0.0, 0.0),
            DVec2::new(10.0, 0.0),
            DVec2::new(10.0, 4.0),
            DVec2::new(4.0, 4.0),
            DVec2::new(4.0, 10.0),
            DVec2::new(0.0, 10.0),
        ];

        assert!(roof(&l, RoofShape::Hipped, 1.0, None).is_none());
        assert!(roof(&rectangle(10.0, 10.0), RoofShape::Flat, 1.0, None).is_none());
        assert!(roof(&[DVec2::ZERO, DVec2::X, DVec2::X * 2.0], RoofShape::Hipped, 1.0, None).is_none());
        // Clockwise or closed, the same roof
        let mut closed: Vec<DVec2> = rectangle(10.0, 10.0).into_iter().rev().collect();

        closed.push(closed[0]);
        assert_eq!(
            roof(&closed, RoofShape::Hipped, 1.0, None).map(|r| r.peak),
            Some(5.0 * HIPPED_SLOPE)
        );
    }

    #[test]
    fn an_outline_rounded_to_a_tile_s_grid_still_takes_its_roof() {
        // A rectangle with a wall bent by a few centimetres (a tile's rounding)
        let rounded = [
            DVec2::new(0.0, 0.0),
            DVec2::new(10.0, 0.0),
            DVec2::new(20.0, 0.05),
            DVec2::new(20.0, 10.0),
            DVec2::new(0.0, 10.0),
        ];

        assert_eq!(
            roof(&rounded, RoofShape::Hipped, 1.0, None).map(|r| r.faces.len()),
            Some(4)
        );
    }

    #[test]
    fn a_nearly_convex_outline_takes_its_hull_s_roof() {
        // A rectangle with a small notch (1 m² of its 100)
        let notched = [
            DVec2::new(0.0, 0.0),
            DVec2::new(4.0, 0.0),
            DVec2::new(4.0, 1.0),
            DVec2::new(5.0, 1.0),
            DVec2::new(5.0, 0.0),
            DVec2::new(10.0, 0.0),
            DVec2::new(10.0, 10.0),
            DVec2::new(0.0, 10.0),
        ];

        assert_eq!(
            roof(&notched, RoofShape::Hipped, 1.0, None).map(|r| r.faces.len()),
            Some(4)
        );
    }

    #[test]
    fn roofs_are_generated_by_size_and_shape() {
        assert_eq!(generated(&rectangle(15.0, 15.0), 1.0), RoofShape::Hipped);
        assert_eq!(generated(&rectangle(25.0, 10.0), 1.0), RoofShape::Gabled);
        assert_eq!(generated(&rectangle(40.0, 30.0), 1.0), RoofShape::Mansard);
        assert_eq!(generated(&rectangle(100.0, 80.0), 1.0), RoofShape::Flat);
        // Square metres from Mercator units
        assert_eq!(generated(&rectangle(0.015, 0.015), 1000.0), RoofShape::Hipped);
        assert_eq!(
            RoofShape::from_number(RoofShape::Gabled.number()),
            Some(RoofShape::Gabled)
        );
    }
}
