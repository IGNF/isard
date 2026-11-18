//! The polygons as the picking tests them (on the CPU: the ground position under the cursor against the polygons), and
//! the prisms a fill is drawn as over the relief

use super::{Polygons, polygon_rings};
use crate::body::geodesy::Body;
use glam::DVec2;

/// Prisms from this far below the body's lowest ground (metres): the chords of the globe sagging under the sphere
/// (-3250 m on the Earth)
const BOTTOM_MARGIN: f64 = 2800.0;
/// …to this high above its highest, times the exaggeration (9400 m on the Earth, above Everest)
const TOP_MARGIN: f64 = 500.0;

/// Altitudes the prisms reach from and to (metres, before exaggeration)
#[must_use]
pub fn prism_range(body: &Body) -> (f64, f64) {
    (body.relief.0 - BOTTOM_MARGIN, body.relief.1 + TOP_MARGIN)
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
mod tests;
