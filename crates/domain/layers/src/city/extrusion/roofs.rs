//! Roofs over the blocks: a roof is the lower envelope of planes rising from its outline's edges into the building
//! (each edge's face is where its plane lies lowest), which gives hipped and pyramidal roofs exactly; a gabled roof
//! keeps the planes of the long edges only, the short ones closed by gable walls; a mansard caps steep planes with a
//! flat top. With equal slopes over a convex outline, it is the roof of the straight skeleton. Over such an outline the
//! envelope's faces are convex polygons, each the outline cut by half-planes; a nearly convex one (a porch, a notch:
//! nine tenths of its convex hull) takes its hull's roof; a concave one is cut into convex parts, a wall carried on
//! from each corner turning inwards (an L in its two wings), each part roofed with the edges along the cuts closed by
//! gables or covered by a slope in line with them, every part's eaves level (a narrower wing's ridge lower). A
//! courtyard, or an outline too ragged (past `MAX_PARTS` parts), keeps a flat roof.

use glam::{DVec2, DVec3};

use isard_graphic_engine::scene::shapes::area;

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

/// A roof: its slopes (and flat tops), its gable walls, and how high its top stands over its foot (metres; a concave
/// outline's narrower wings lower, their eaves level with the rest)
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Roof {
    /// Slopes and flat tops
    pub faces: Vec<RoofFace>,
    /// Gable walls, standing on the walls' top
    pub gables: Vec<RoofFace>,
    /// Height of its top over its foot (metres)
    pub peak: f64,
}

// The sizes and slopes below are isard's own, for ordinary houses and blocks to look right: no standard gives them

/// Slopes of the roofs (rise over run): hipped and pyramidal 30°, gabled 35°, a mansard's 70° up to its flat top
const HIPPED_SLOPE: f64 = 0.577;
const GABLED_SLOPE: f64 = 0.7;
const MANSARD_SLOPE: f64 = 2.75;
/// Height of a mansard's slopes, under its flat top (metres)
const MANSARD_HEIGHT: f64 = 3.5;
/// Most convex parts a concave outline is roofed in: past it, flat (an outline too ragged for a roof to read)
const MAX_PARTS: usize = 6;
/// A generated roof's building: under this area (square metres) hipped (or gabled), under `MANSARD_AREA` a mansard,
/// past it flat
const HIPPED_AREA: f64 = 450.0;
/// A generated roof's building: under this area (square metres) and past `HIPPED_AREA`, a mansard
const MANSARD_AREA: f64 = 3000.0;
/// A generated roof's small building at least this long for its width (its smallest bounding rectangle): gabled
const GABLED_ASPECT: f64 = 1.4;
/// Lengths, heights and areas under this count as none (metres, square metres: a micrometre)
const TOLERANCE: f64 = 1e-6;
/// The sine of a turn under which a ring goes straight on (a corner neither turning left nor inwards)
const STRAIGHT: f64 = 1e-9;

/// A roof's generated shape over an outline of no `roof:shape` (`metres`: metres per Mercator unit there): a small
/// building's hipped roof (gabled if it is long), a middling one's mansard, a large one's flat roof
#[must_use]
pub fn generated(ring: &[DVec2], metres: f64) -> RoofShape {
    let Some(outline) = cleaned(ring) else {
        return RoofShape::Flat;
    };
    let square_metres = (area(&outline) / 2.0).abs() * metres * metres;
    let (_, aspect) = long_axis(&outline);

    if square_metres < HIPPED_AREA {
        if aspect >= GABLED_ASPECT {
            RoofShape::Gabled
        } else {
            RoofShape::Hipped
        }
    } else if square_metres < MANSARD_AREA {
        RoofShape::Mansard
    } else {
        RoofShape::Flat
    }
}

/// The roof of `shape` over an outer ring (Mercator, closing point optional; `metres`: metres per Mercator unit there),
/// `height` metres high if given (else, or not a height, as its slopes make it; flat at 0): over a convex (or nearly convex) outline, one roof; over
/// a concave one, a roof over each of its convex parts, their eaves level (`decompose`: an L's narrower wing meets its
/// body's slope under a gable); none for a flat roof or an outline it cannot be built over (degenerate, too ragged)
#[must_use]
pub fn roof(ring: &[DVec2], shape: RoofShape, metres: f64, height: Option<f64>) -> Option<Roof> {
    if shape == RoofShape::Flat || metres.is_nan() || metres <= 0.0 || height == Some(0.0) {
        return None;
    }

    let outline = cleaned(ring)?;
    let center = outline.iter().sum::<DVec2>() / outline.len() as f64;
    // In metres around the center: the slopes' run in metres
    let local: Vec<DVec2> = outline.iter().map(|&p| (p - center) * metres).collect();
    let parts = match convex_enough(&local) {
        Some(convex) => {
            let edges = convex.len();

            vec![(convex, vec![false; edges])]
        }
        None => decompose(&local)?,
    };

    let built: Vec<PartRoof> = parts
        .iter()
        .filter_map(|(part, interior)| part_roof(part, interior, shape))
        .collect();
    let top = built.iter().fold(0.0, |m: f64, r| m.max(r.peak));

    if built.is_empty() || top.is_nan() || top <= TOLERANCE {
        return None;
    }

    let scale = height.filter(|h| h.is_finite() && *h > 0.0).map_or(1.0, |h| h / top);
    // A point of the roof: back in Mercator, its depth under the top in metres (every part's eaves level)
    let point = |q: DVec2, h: f64| (center + q / metres, (top - h) * scale);
    let mut out = Roof {
        peak: top * scale,
        ..Roof::default()
    };

    for part in &built {
        for (face, plane) in &part.faces {
            out.faces.push(RoofFace {
                points: face.iter().map(|&q| point(q, height_on(*plane, q))).collect(),
                normal: DVec3::new(-plane.0.x, -plane.0.y, 1.0).normalize(),
            });
        }
        for (profile, normal) in &part.gables {
            out.gables.push(RoofFace {
                points: profile.iter().map(|&(q, h)| point(q, h)).collect(),
                normal: DVec3::new(normal.x, normal.y, 0.0),
            });
        }
    }

    Some(out)
}

/// The roof of one convex part (metres around the outline's center): its faces with their planes, its gable walls
/// (their points with their height over the walls' top, their outward normal) and its top's height
struct PartRoof {
    faces: Vec<(Vec<DVec2>, Plane)>,
    gables: Vec<(Vec<(DVec2, f64)>, DVec2)>,
    peak: f64,
}

/// The roof of `shape` over a convex part, counterclockwise: a plane rising from each of its edges but the
/// `interior` ones (shared with another part) and, for a gabled roof, the short ones; gable walls along those
fn part_roof(local: &[DVec2], interior: &[bool], shape: RoofShape) -> Option<PartRoof> {
    let (planes, sloped) = planes(local, interior, shape);

    if planes.len() < 2 {
        return None;
    }

    let faces = envelope(local, &planes);
    let mut peak: f64 = 0.0;

    for (face, plane) in &faces {
        for &q in face {
            peak = peak.max(height_on(*plane, q));
        }
    }
    if peak.is_nan() || peak <= TOLERANCE {
        return None;
    }

    let gables = gables(local, &sloped, &faces);

    Some(PartRoof { faces, gables, peak })
}

/// The edge of a ring from its point `i` to the next
fn edge(ring: &[DVec2], i: usize) -> (DVec2, DVec2) {
    (ring[i], ring[(i + 1) % ring.len()])
}

/// The planes of a convex part's roof, z = a·q + b: one per sloped edge (rising into the part, on the left of a
/// counterclockwise ring), a mansard's flat top; and which of its edges are sloped
fn planes(local: &[DVec2], interior: &[bool], shape: RoofShape) -> (Vec<Plane>, Vec<bool>) {
    let (axis, _) = long_axis(local);
    let mut planes: Vec<Plane> = Vec::new();
    let mut sloped = vec![false; local.len()];

    for (i, is_sloped) in sloped.iter_mut().enumerate() {
        let (a, b) = edge(local, i);
        let direction = (b - a).normalize();
        let slope = match shape {
            _ if interior.get(i).copied().unwrap_or(false) => continue,
            RoofShape::Gabled if direction.dot(axis).abs() < std::f64::consts::FRAC_1_SQRT_2 => continue,
            RoofShape::Gabled => GABLED_SLOPE,
            RoofShape::Mansard => MANSARD_SLOPE,
            _ => HIPPED_SLOPE,
        };
        let inward = DVec2::new(-direction.y, direction.x);

        *is_sloped = true;
        planes.push((inward * slope, -inward.dot(a) * slope));
    }
    if shape == RoofShape::Mansard {
        planes.push((DVec2::ZERO, MANSARD_HEIGHT));
    }

    (planes, sloped)
}

/// The lower envelope of planes over a convex part: each plane's face, the part where it lies under every other
/// plane (none for a plane lying under no other anywhere)
fn envelope(local: &[DVec2], planes: &[Plane]) -> Vec<(Vec<DVec2>, Plane)> {
    let mut faces: Vec<(Vec<DVec2>, Plane)> = Vec::with_capacity(planes.len());

    'planes: for (k, &plane) in planes.iter().enumerate() {
        let mut face = local.to_vec();

        for (j, other) in planes.iter().enumerate() {
            if j != k {
                face = clip(&face, plane.0 - other.0, plane.1 - other.1);
                if face.len() < 3 {
                    continue 'planes;
                }
            }
        }

        let face = distinct(face);

        if face.len() >= 3 && area(&face) / 2.0 > TOLERANCE {
            faces.push((face, plane));
        }
    }

    faces
}

/// A gable wall over each edge of a convex part without a slope: the roof's points on the edge from end to end, and
/// the wall's outward normal (none where a slope in line with it rises from the edge, as along a cut carrying a wall
/// on)
fn gables(local: &[DVec2], sloped: &[bool], faces: &[(Vec<DVec2>, Plane)]) -> Vec<(Vec<(DVec2, f64)>, DVec2)> {
    let mut gables = Vec::new();

    for i in (0..local.len()).filter(|&i| !sloped[i]) {
        let (a, b) = edge(local, i);
        let direction = (b - a).normalize();
        let length = a.distance(b);
        // The roof's points on the edge: how far along it, the point, its height
        let mut profile: Vec<(f64, DVec2, f64)> = Vec::new();

        for (face, plane) in faces {
            for &q in face {
                let along = (q - a).dot(direction);
                let on_edge = (q - a).perp_dot(direction).abs() < TOLERANCE;

                if on_edge && (-TOLERANCE..=length + TOLERANCE).contains(&along) {
                    profile.push((along, q, height_on(*plane, q)));
                }
            }
        }
        sort_few(&mut profile, |p| p.0);
        profile.dedup_by(|x, y| (x.0 - y.0).abs() < TOLERANCE);
        if profile.len() >= 3 && profile.iter().any(|&(.., h)| h > TOLERANCE) {
            let points = profile.iter().map(|&(_, q, h)| (q, h)).collect();

            gables.push((points, DVec2::new(direction.y, -direction.x)));
        }
    }

    gables
}

/// A handful of items sorted in place by a key (the standard sort would weigh on the WebAssembly modules)
fn sort_few<T>(items: &mut [T], key: impl Fn(&T) -> f64) {
    for k in 1..items.len() {
        let mut j = k;

        while j > 0 && key(&items[j - 1]) > key(&items[j]) {
            items.swap(j - 1, j);
            j -= 1;
        }
    }
}

/// A plane of a roof, its height `a·q + b` over the walls' top at `q` (metres around the outline's center)
type Plane = (DVec2, f64);

/// The height of a plane at a point
fn height_on((a, b): Plane, q: DVec2) -> f64 {
    a.dot(q) + b
}

/// A ring as a counterclockwise outline (as `area` counts it: with y going up; on the map, whose y goes south, it turns
/// clockwise), its closing point, repeated points and
/// those where it turns by less than some 6° from the last one kept dropped (a tile's outlines are rounded to its grid: a
/// straight wall zigzags a little; a round tower finely drawn turns a little at each point, and keeps one in a few), and
/// the tip of a spike as thin; none if degenerate
fn cleaned(ring: &[DVec2]) -> Option<Vec<DVec2>> {
    let mut points: Vec<DVec2> = ring.iter().copied().filter(|p| p.is_finite()).collect();

    if points.len() > 1 && points.first() == points.last() {
        points.pop();
    }
    points.dedup();

    // From its sharpest corner on, a point kept whatever it is
    let first = (0..points.len()).max_by(|&i, &j| turn(&points, i).abs().total_cmp(&turn(&points, j).abs()))?;

    points.rotate_left(first);

    let mut kept = vec![points[0]];

    for (i, &point) in points.iter().enumerate().skip(1) {
        let into = point - kept[kept.len() - 1];
        let out = points[(i + 1) % points.len()] - point;

        if sine_between(into, out).abs() > 0.1 {
            kept.push(point);
        }
    }

    let signed = area(&kept);

    if kept.len() < 3 || signed == 0.0 || signed.is_nan() {
        return None;
    }

    Some(if signed > 0.0 {
        kept
    } else {
        kept.into_iter().rev().collect()
    })
}

/// The sine of the angle from `a` to `b`
fn sine_between(a: DVec2, b: DVec2) -> f64 {
    a.perp_dot(b) / (a.length() * b.length()).max(f64::MIN_POSITIVE)
}

/// The sine of the turn of a ring at its point `i` (positive to the left of a counterclockwise ring)
fn turn(points: &[DVec2], i: usize) -> f64 {
    let n = points.len();
    let a = points[i] - points[(i + n - 1) % n];
    let b = points[(i + 1) % n] - points[i];

    sine_between(a, b)
}

/// Whether a counterclockwise ring turns left at every point (or goes straight on, as where a part was cut)
fn is_convex(ring: &[DVec2]) -> bool {
    (0..ring.len()).all(|i| turn(ring, i) > -STRAIGHT)
}

/// A counterclockwise ring if convex, or its convex hull if it covers nine tenths of it (a porch, a notch); none
/// otherwise
fn convex_enough(ring: &[DVec2]) -> Option<Vec<DVec2>> {
    if is_convex(ring) {
        return Some(ring.to_vec());
    }

    let hull = hull(ring);

    (hull.len() >= 3 && area(ring).abs() >= 0.9 * area(&hull).abs()).then_some(hull)
}

/// A part of an outline: its points, counterclockwise, and which of its edges (from each point to the next) it shares
/// with another part
type Part = (Vec<DVec2>, Vec<bool>);

/// A simple counterclockwise ring cut into convex parts, a wall at a time carried on from a corner turning inwards to
/// the wall it meets (the shortest such cut first): an L cut across where its wings meet, its edges along the cut
/// kept; none if more than `MAX_PARTS` parts
fn decompose(ring: &[DVec2]) -> Option<Vec<Part>> {
    let mut todo: Vec<Part> = vec![(ring.to_vec(), vec![false; ring.len()])];
    let mut parts = Vec::new();

    while let Some(part) = todo.pop() {
        match cut(&part) {
            Some((a, b)) => {
                todo.push(a);
                todo.push(b);
            }
            None => parts.push(part),
        }
        if parts.len() + todo.len() > MAX_PARTS {
            return None;
        }
    }

    Some(parts)
}

/// A part cut in two from its corner turning inwards along the shortest of the walls it carries on there, to the
/// first edge met; none if convex
fn cut(part: &Part) -> Option<(Part, Part)> {
    let (points, interior) = part;
    let n = points.len();
    // The shortest cut: its length, the corner, the edge it meets and where
    let mut best: Option<(f64, usize, usize, DVec2)> = None;

    for i in (0..n).filter(|&i| turn(points, i) < -STRAIGHT) {
        let corner = points[i];

        // Each of the two walls meeting at the corner, carried on past it
        for wall in [corner - points[(i + n - 1) % n], corner - points[(i + 1) % n]] {
            let direction = wall.normalize();

            for j in (0..n).filter(|&j| j != i && (j + 1) % n != i) {
                let (a, b) = edge(points, j);
                let side = b - a;
                let across = direction.perp_dot(side);

                if across.abs() < 1e-12 {
                    continue;
                }

                // corner + t·direction = a + u·side
                let t = (a - corner).perp_dot(side) / across;
                let u = (a - corner).perp_dot(direction) / across;

                if t > 1e-9 && (-1e-9..=1.0 + 1e-9).contains(&u) && best.is_none_or(|(length, ..)| t < length) {
                    best = Some((t, i, j, a + side * u.clamp(0.0, 1.0)));
                }
            }
        }
    }

    let (_, i, j, hit) = best?;
    // From the corner round to the edge met then back across the cut, and from there round to the corner
    let mut first: Part = (Vec::new(), Vec::new());

    push_round(&mut first, part, i, (j + 1) % n);
    first.0.push(hit);
    first.1.push(true);

    let mut second: Part = (vec![hit], vec![interior[j]]);

    push_round(&mut second, part, (j + 1) % n, i);
    second.0.push(points[i]);
    second.1.push(true);

    Some((without_repeats(first), without_repeats(second)))
}

/// The points of a part from `from` round to `to` (excluded), each with its edge's flag, pushed onto another
fn push_round(onto: &mut Part, (points, interior): &Part, from: usize, to: usize) {
    let mut k = from;

    while k != to {
        onto.0.push(points[k]);
        onto.1.push(interior[k]);
        k = (k + 1) % points.len();
    }
}

/// A part without its points repeated (a cut meeting a corner), each edge left keeping its flag
fn without_repeats((points, interior): Part) -> Part {
    let mut out: Part = (Vec::with_capacity(points.len()), Vec::with_capacity(points.len()));

    for (k, &p) in points.iter().enumerate() {
        let last = out.0.len().wrapping_sub(1);

        if out.0.get(last).is_some_and(|q| q.distance_squared(p) < 1e-18) {
            // The edge from the point kept is this one's
            out.1[last] = interior[k];
        } else {
            out.0.push(p);
            out.1.push(interior[k]);
        }
    }
    if out.0.len() > 1 && out.0[0].distance_squared(out.0[out.0.len() - 1]) < 1e-18 {
        out.0.pop();
        out.1.pop();
    }

    out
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

/// The direction of a ring's longest side as its smallest bounding rectangle over its edges' directions has it, and
/// that rectangle's length over its width
fn long_axis(ring: &[DVec2]) -> (DVec2, f64) {
    // The smallest rectangle so far: its area, its long side's direction, its length over its width
    let mut smallest = f64::INFINITY;
    let mut axis = DVec2::X;
    let mut aspect = 1.0;

    for i in 0..ring.len() {
        let (a, b) = edge(ring, i);
        let side = b - a;

        if side.length_squared() <= 0.0 {
            continue;
        }

        // The rectangle along this edge
        let along = side.normalize();
        let across = DVec2::new(-along.y, along.x);
        let mut lo = DVec2::INFINITY;
        let mut hi = DVec2::NEG_INFINITY;

        for p in ring {
            let at = DVec2::new(p.dot(along), p.dot(across));

            lo = lo.min(at);
            hi = hi.max(at);
        }

        let span = hi - lo;
        let rectangle = span.x * span.y;

        if rectangle < smallest {
            smallest = rectangle;
            axis = if span.x >= span.y { along } else { across };
            aspect = span.max_element() / span.min_element().max(1e-12);
        }
    }

    (axis, aspect)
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

    #[test]
    fn a_round_outline_finely_drawn_keeps_its_shape() {
        let radius = 500.0;
        let ring: Vec<DVec2> = (0..200)
            .map(|i| DVec2::from_angle(std::f64::consts::TAU * f64::from(i) / 200.0) * radius)
            .collect();
        let kept = cleaned(&ring).expect("a round tower is an outline");

        assert!(kept.len() < 100, "{} points", kept.len());
        assert!((area(&kept).abs() / area(&ring).abs() - 1.0).abs() < 0.02);
    }

    #[test]
    fn a_roof_0_metres_high_is_flat() {
        let ring = rectangle(20.0, 10.0);

        assert!(roof(&ring, RoofShape::Hipped, 1.0, None).is_some());
        assert!(roof(&ring, RoofShape::Hipped, 1.0, Some(f64::NAN)).is_some());
        assert!(roof(&ring, RoofShape::Hipped, 1.0, Some(0.0)).is_none());
    }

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
        // Flat, degenerate: none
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
    fn an_l_s_wings_take_a_roof_each_meeting_over_their_shared_edge() {
        let l = [
            DVec2::new(0.0, 0.0),
            DVec2::new(20.0, 0.0),
            DVec2::new(20.0, 8.0),
            DVec2::new(8.0, 8.0),
            DVec2::new(8.0, 20.0),
            DVec2::new(0.0, 20.0),
        ];
        let l_roof = roof(&l, RoofShape::Hipped, 1.0, None).expect("a roof");

        // Cut across where the wings meet: the wing closed by a gable there, the body's slope rising along the cut
        assert_eq!(l_roof.gables.len(), 1);
        // A wing 4 m wide on the body: its ridge 2 m in, lower than the body's by 2 m at 30° (its gable's top)
        let narrow = [
            DVec2::new(0.0, 0.0),
            DVec2::new(20.0, 0.0),
            DVec2::new(20.0, 8.0),
            DVec2::new(4.0, 8.0),
            DVec2::new(4.0, 20.0),
            DVec2::new(0.0, 20.0),
        ];
        let narrow_roof = roof(&narrow, RoofShape::Hipped, 1.0, None).expect("a roof");
        let gable_top = narrow_roof.gables[0].points.iter().fold(f64::MAX, |m, p| m.min(p.1));

        assert!((gable_top - 2.0 * HIPPED_SLOPE).abs() < 1e-9, "{gable_top}");
        // Both 8 m wide: their tops as high, 4 m in at 30°
        assert!((l_roof.peak - 4.0 * HIPPED_SLOPE).abs() < 1e-9);
        assert!(l_roof.faces.iter().all(|f| f.points.iter().all(|p| p.1 > -1e-9)));
        // A comb of many teeth: too ragged, flat
        let mut comb = vec![DVec2::new(0.0, 0.0), DVec2::new(40.0, 0.0), DVec2::new(40.0, 10.0)];

        for k in (0..10).rev() {
            let x = f64::from(k) * 4.0;

            comb.extend([
                DVec2::new(x + 3.0, 10.0),
                DVec2::new(x + 3.0, 15.0),
                DVec2::new(x + 1.0, 15.0),
                DVec2::new(x + 1.0, 10.0),
            ]);
        }
        comb.push(DVec2::new(0.0, 10.0));
        assert!(roof(&comb, RoofShape::Hipped, 1.0, None).is_none());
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
