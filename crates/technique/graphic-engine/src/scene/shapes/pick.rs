//! The polygons as the picking tests them (on the CPU: the ground position under the cursor against the polygons), and
//! the prisms a fill is drawn as over the relief

use super::{Polygons, polygon_rings};
use glam::DVec2;

/// Prisms from this far below the body's lowest ground (metres): the chords of the globe sagging under the sphere
/// (-3250 m on the Earth, whose lowest ground is the Dead Sea's shore at -450 m)
const BOTTOM_MARGIN: f64 = 2800.0;
/// …to this high above its highest, times the exaggeration (9400 m on the Earth, above Everest)
const TOP_MARGIN: f64 = 500.0;

/// Altitudes the prisms reach from and to (metres, before exaggeration), over a body's relief: its lowest and highest
/// ground (`isard_geodesy::body::Body::relief`)
#[must_use]
pub fn prism_range((lowest, highest): (f64, f64)) -> (f64, f64) {
    (lowest - BOTTOM_MARGIN, highest + TOP_MARGIN)
}

/// Whether a point lies inside a polygon's rings, even-odd (the holes cut out)
#[must_use]
pub fn contains<'a>(rings: impl Iterator<Item = &'a [DVec2]>, p: DVec2) -> bool {
    let mut inside = false;

    for ring in rings {
        let n = ring.len();

        for i in 0..n {
            let (a, b) = (ring[i], ring[(i + 1) % n]);

            if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x) {
                inside = !inside;
            }
        }
    }

    inside
}

/// A polygon as the picking tests it: its feature, its bounds (empty without a point), its rings (`polygon_rings`)
pub struct Pick {
    /// The feature of the polygon
    pub feature: u32,
    /// Lower bound of its points (infinite without one)
    pub min: DVec2,
    /// Upper bound of its points
    pub max: DVec2,
    /// Its rings among the polygons'
    pub rings: std::ops::Range<usize>,
}

impl Pick {
    /// Whether `m` lies in the polygon (`polygons`: those it was made from)
    #[must_use]
    pub fn holds(&self, polygons: &Polygons, m: DVec2) -> bool {
        m.x >= self.min.x
            && m.y >= self.min.y
            && m.x <= self.max.x
            && m.y <= self.max.y
            && contains(polygons.rings(self.rings.clone()), m)
    }
}

/// The polygons as the picking tests them
#[must_use]
pub fn picks_of(polygons: &Polygons, feature: &[u32]) -> Vec<Pick> {
    polygon_rings(polygons)
        .enumerate()
        .map(|(p, rings)| {
            let (min, max) = polygons
                .rings(rings.clone())
                .flatten()
                .fold((DVec2::INFINITY, DVec2::NEG_INFINITY), |(a, b), &q| {
                    (a.min(q), b.max(q))
                });

            Pick {
                feature: feature.get(p).copied().unwrap_or(u32::MAX),
                min,
                max,
                rings,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prisms_reach_through_the_relief_of_the_body() {
        // The Earth's from under the Dead Sea to above Everest; Mars's from under Hellas to above Olympus Mons
        assert_eq!(prism_range((-450.0, 8900.0)), (-3250.0, 9400.0));

        let (bottom, top) = prism_range((-8300.0, 21_300.0));

        assert!(bottom < -8201.0 - 2000.0 && top > 21_241.0, "{bottom} {top}");
    }

    #[test]
    fn polygons_hold_their_inside_holes_cut_out() {
        let square = |o: f64, s: f64| {
            vec![
                DVec2::new(o, o),
                DVec2::new(o + s, o),
                DVec2::new(o + s, o + s),
                DVec2::new(o, o + s),
            ]
        };
        let rings = [square(0.0, 1.0), square(0.25, 0.5)];
        let inside = |p: DVec2| contains(rings.iter().map(Vec::as_slice), p);

        assert!(inside(DVec2::new(0.1, 0.1)));
        assert!(!inside(DVec2::new(0.5, 0.5)));
        assert!(!inside(DVec2::new(1.5, 0.5)));
    }

    #[test]
    fn malformed_polygons_keep_only_the_rings_there_are() {
        let points = [DVec2::ZERO, DVec2::X, DVec2::ONE, DVec2::Y];
        // Polygon 0 claims every ring there could be, polygon 1 starts past the rings, polygons 2 and 3 run backwards
        // or start inside polygon 0: no ring is shared
        let polygons = Polygons {
            points: &points,
            ring_start: &[0, 4, u32::MAX],
            polygon_start: &[0, u32::MAX, 1, 0, u32::MAX],
        };
        let picks = picks_of(&polygons, &[3]);

        assert_eq!(picks.len(), 4);
        assert_eq!(picks[0].rings, 0..2);

        let rings: Vec<&[DVec2]> = polygons.rings(0..2).collect();

        assert!(rings[1].is_empty(), "the ring past the points is empty");
        assert!(contains(rings.into_iter(), DVec2::splat(0.5)));
        assert_eq!((picks[0].feature, picks[1].feature), (3, u32::MAX));
        for pick in &picks[1..] {
            assert!(pick.rings.is_empty() && !pick.min.is_finite());
        }

        let empty = Polygons {
            points: &[],
            ring_start: &[],
            polygon_start: &[],
        };

        assert!(picks_of(&empty, &[]).is_empty());
    }
}
