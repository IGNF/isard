//! Where a polygon's label stands: its pole of inaccessibility, its inner point the furthest from its outline, as
//! `MapLibre` (`findPoleOfInaccessibility`, after Mapbox's `polylabel`).

use glam::DVec2;
use std::cmp::Ordering;
use std::collections::BinaryHeap;

/// A square the pole may lie in
struct Cell {
    center: DVec2,
    /// Half its side
    half: f64,
    /// From its center to the outline, negative outside the polygon
    distance: f64,
}

impl Cell {
    fn new(center: DVec2, half: f64, rings: &[Vec<DVec2>]) -> Self {
        Self {
            center,
            half,
            distance: signed_distance(rings, center),
        }
    }

    /// The most a point of the square can be from the outline
    fn furthest(&self) -> f64 {
        self.distance + self.half * std::f64::consts::SQRT_2
    }
}

impl Ord for Cell {
    fn cmp(&self, other: &Self) -> Ordering {
        self.furthest().total_cmp(&other.furthest())
    }
}

impl PartialOrd for Cell {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for Cell {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other).is_eq()
    }
}

impl Eq for Cell {}

/// The distance from a point to the outline of a polygon (its outer ring, then its holes), negative outside it
fn signed_distance(rings: &[Vec<DVec2>], p: DVec2) -> f64 {
    let mut inside = false;
    let mut nearest = f64::INFINITY;

    for ring in rings {
        let ends = ring.iter().zip(ring.iter().cycle().skip(1));

        for (&a, &b) in ends {
            if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
                inside = !inside;
            }

            let along = b - a;
            let t = if along.length_squared() > 0.0 {
                ((p - a).dot(along) / along.length_squared()).clamp(0.0, 1.0)
            } else {
                0.0
            };

            nearest = nearest.min(p.distance_squared(a + along * t));
        }
    }

    if inside { nearest.sqrt() } else { -nearest.sqrt() }
}

/// The centroid of a ring, its first point without an area
fn centroid(ring: &[DVec2]) -> Option<DVec2> {
    let &origin = ring.first()?;
    let (mut area, mut moment) = (0.0, DVec2::ZERO);

    for (&a, &b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
        let (a, b) = (a - origin, b - origin);
        let cross = a.perp_dot(b);

        area += cross * 3.0;
        moment += (a + b) * cross;
    }

    Some(if area == 0.0 { origin } else { origin + moment / area })
}

/// Squares at most along the longer side of a polygon's box, to begin with
const MOST_ACROSS: f64 = 4096.0;

/// The point of a polygon the furthest from its outline, within `precision`; its first point for a polygon of no width,
/// None without a point
pub(super) fn pole_of_inaccessibility(rings: &[Vec<DVec2>], precision: f64) -> Option<DVec2> {
    let outline = rings.first()?;
    let (min, max) = outline
        .iter()
        .fold((DVec2::INFINITY, DVec2::NEG_INFINITY), |(min, max), &p| {
            (min.min(p), max.max(p))
        });
    let extent = max - min;
    let side = extent.min_element();

    if side.is_nan() || side <= 0.0 {
        return outline.first().copied();
    }

    // The polygon's box covered with squares of its shorter side, larger ones for a box so thin that they would be
    // millions (a damaged tile's)
    let side = side.max(extent.max_element() / MOST_ACROSS);
    let half = side / 2.0;
    let count = (extent / side).ceil();
    let mut cells: BinaryHeap<Cell> = (0..count.x as u32)
        .flat_map(|i| (0..count.y as u32).map(move |j| DVec2::new(f64::from(i), f64::from(j))))
        .map(|at| Cell::new(min + at * side + half, half, rings))
        .collect();
    // The centroid, a good first guess
    let mut best = Cell::new(centroid(outline)?, 0.0, rings);

    // The most promising square first, cut in four until none can be better by `precision`
    while let Some(cell) = cells.pop() {
        let (center, half, furthest) = (cell.center, cell.half / 2.0, cell.furthest());

        if cell.distance > best.distance {
            best = cell;
        }
        if furthest - best.distance <= precision {
            // The other squares are less promising still
            break;
        }
        for corner in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
            cells.push(Cell::new(center + DVec2::from(corner) * half, half, rings));
        }
    }

    Some(best.center)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ring(points: &[[f64; 2]]) -> Vec<DVec2> {
        points.iter().map(|&p| DVec2::from(p)).collect()
    }

    #[test]
    fn a_ring_a_billion_long_and_one_wide_is_labelled_without_a_billion_squares() {
        let length = f64::from(1 << 30);
        let thin = ring(&[[0.0, 0.0], [length, 0.0], [length, 1.0], [0.0, 1.0]]);
        let pole = pole_of_inaccessibility(&[thin], 16.0).unwrap();

        assert!(
            (0.0..=length).contains(&pole.x) && (0.0..=1.0).contains(&pole.y),
            "{pole}"
        );
    }

    #[test]
    fn a_square_is_labelled_at_its_center() {
        let square = ring(&[[1000.0, 1000.0], [3000.0, 1000.0], [3000.0, 3000.0], [1000.0, 3000.0]]);

        assert_eq!(pole_of_inaccessibility(&[square], 16.0), Some(DVec2::splat(2000.0)));
    }

    #[test]
    fn a_polygon_bent_round_its_centroid_is_labelled_inside() {
        // An L whose foot, 400 wide, is its widest part
        let bent = ring(&[
            [0.0, 0.0],
            [100.0, 0.0],
            [100.0, 1000.0],
            [1000.0, 1000.0],
            [1000.0, 1400.0],
            [0.0, 1400.0],
        ]);
        let pole = pole_of_inaccessibility(std::slice::from_ref(&bent), 1.0).unwrap();

        assert!(signed_distance(&[bent], pole) > 198.0, "{pole}");
    }

    #[test]
    fn a_hole_is_avoided_and_a_polygon_of_no_width_gives_its_first_point() {
        let outline = ring(&[[0.0, 0.0], [100.0, 0.0], [100.0, 100.0], [0.0, 100.0]]);
        let hole = ring(&[[20.0, 20.0], [80.0, 20.0], [80.0, 80.0], [20.0, 80.0]]);
        let rings = [outline, hole];
        let pole = pole_of_inaccessibility(&rings, 1.0).unwrap();

        assert!(signed_distance(&rings, pole) > 9.0, "{pole}");
        assert_eq!(
            pole_of_inaccessibility(&[ring(&[[5.0, 5.0], [9.0, 5.0]])], 1.0),
            Some(DVec2::splat(5.0))
        );
        assert_eq!(pole_of_inaccessibility(&[], 1.0), None);
    }
}
