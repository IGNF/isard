//! The volumes' shapes, in longitudes and latitudes: a feature's polygons as they are, its points as circles of a
//! radius, its lines as corridors of a width (their sides offset and mitered, their ends round); and which of them hold
//! a point, which stretches of a track they hold.

use glam::DVec2;
use isard_geodesy::crs::mercator;

/// Earth radius (metres) the circles and corridors are laid out with
const EARTH_RADIUS: f64 = 6_371_008.8;

/// Points of a circle
pub const CIRCLE_POINTS: usize = 72;

/// Points of a corridor's round end
const CAP_POINTS: usize = 12;

/// A polygon: its outline, then its holes, each a closed ring of longitudes and latitudes
pub type Polygon = Vec<Vec<DVec2>>;

/// The point `distance` metres from `from` (longitude, latitude) towards `bearing` (radians from north), on the sphere
#[must_use]
pub fn destination(from: DVec2, distance: f64, bearing: f64) -> DVec2 {
    let d = distance / EARTH_RADIUS;
    let (lat, lon) = (from.y.to_radians(), from.x.to_radians());
    let lat2 = (lat.sin() * d.cos() + lat.cos() * d.sin() * bearing.cos()).asin();
    let lon2 = lon + (bearing.sin() * d.sin() * lat.cos()).atan2(d.cos() - lat.sin() * lat2.sin());

    DVec2::new(lon2.to_degrees(), lat2.to_degrees())
}

/// A closed ring of `points` points round `center` at `radius` metres, the first one north of it
#[must_use]
pub fn circle(center: DVec2, radius: f64, points: usize) -> Vec<DVec2> {
    let mut ring: Vec<DVec2> = (0..points)
        .map(|i| destination(center, radius, std::f64::consts::TAU * i as f64 / points as f64))
        .collect();

    ring.push(ring.first().copied().unwrap_or(center));
    ring
}

/// A line's corridor `width` metres across, a closed ring: its sides offset and joined (mitered, a miter at most twice
/// the half width), its ends round; laid out in metres east and north of its first point. A single point: its circle
#[must_use]
pub fn corridor(line: &[DVec2], width: f64) -> Vec<DVec2> {
    let half = width / 2.0;
    let &[first, ..] = line else { return Vec::new() };

    if line.len() < 2 {
        return circle(first, half, CIRCLE_POINTS);
    }

    let metres_per_degree = EARTH_RADIUS * 1f64.to_radians();
    let east = first.y.to_radians().cos() * metres_per_degree;
    let local: Vec<DVec2> = line
        .iter()
        .map(|p| DVec2::new((p.x - first.x) * east, (p.y - first.y) * metres_per_degree))
        .collect();
    let back = |p: DVec2| DVec2::new(first.x + p.x / east, first.y + p.y / metres_per_degree);
    let direction = |a: DVec2, b: DVec2| (b - a).try_normalize().unwrap_or(DVec2::ZERO);
    let last = local.len() - 1;
    // The points of one side (`side`: 1 on the left, -1 on the right), from the first point to the last
    let side = |side: f64| -> Vec<DVec2> {
        local
            .iter()
            .enumerate()
            .map(|(i, &p)| {
                let before = direction(local[i.saturating_sub(1)], local[if i == 0 { 1 } else { i }]);
                let after = direction(local[if i == last { i - 1 } else { i }], local[(i + 1).min(last)]);
                let normal = DVec2::new(-(before.y + after.y), before.x + after.x);
                let length = normal.length();
                let normal = if length > 0.0 { normal / length } else { normal };
                let cos = normal.x * -before.y + normal.y * before.x;
                let miter = half / cos.abs().max(0.5);

                back(p + side * normal * miter)
            })
            .collect()
    };
    // A round end at `p`, from the left side to the right, facing `towards`
    let cap = |p: DVec2, towards: DVec2| -> Vec<DVec2> {
        (1..CAP_POINTS)
            .map(|i| {
                let angle = std::f64::consts::FRAC_PI_2 - std::f64::consts::PI * i as f64 / CAP_POINTS as f64;
                let (sin, cos) = angle.sin_cos();

                back(p + half * DVec2::new(towards.x * cos - towards.y * sin, towards.y * cos + towards.x * sin))
            })
            .collect()
    };
    let end = direction(local[last - 1], local[last]);
    let start = direction(local[1], local[0]);
    let mut right = side(-1.0);

    right.reverse();

    let mut ring = side(1.0);

    ring.extend(cap(local[last], end));
    ring.extend(right);
    ring.extend(cap(local[0], start));
    ring.push(ring[0]);
    ring
}

/// Whether a ring holds a point (its crossings, in degrees)
fn ring_holds(ring: &[DVec2], p: DVec2) -> bool {
    let mut inside = false;

    for (i, &a) in ring.iter().enumerate() {
        let b = ring[(i + 1) % ring.len()];

        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            inside = !inside;
        }
    }

    inside
}

/// Whether a polygon holds a point: inside its outline, out of its holes
#[must_use]
pub fn holds(polygon: &Polygon, p: DVec2) -> bool {
    match polygon.split_first() {
        Some((outline, holes)) => ring_holds(outline, p) && !holes.iter().any(|hole| ring_holds(hole, p)),
        None => false,
    }
}

/// The features of a volume layer as the page gives them, in longitudes and latitudes: their polygons, their points
/// (circles of their feature's `radius`), their lines (corridors of their feature's `width`)
pub struct VolumeFeatures<'a> {
    /// Points of every polygon's rings, one after the other
    pub polygon_points: &'a [DVec2],
    /// Where each ring starts in `polygon_points`, with one more entry for the end of the last
    pub ring_start: &'a [u32],
    /// Where each polygon starts in the rings, with one more entry for the end of the last
    pub polygon_start: &'a [u32],
    /// The feature of each polygon
    pub polygon_feature: &'a [u32],
    /// The points, a circle each
    pub points: &'a [DVec2],
    /// The feature of each point
    pub point_feature: &'a [u32],
    /// Points of every line, one after the other
    pub line_points: &'a [DVec2],
    /// Where each line starts in `line_points`, with one more entry for the end of the last
    pub line_start: &'a [u32],
    /// The feature of each line
    pub line_feature: &'a [u32],
    /// Per feature, its circles' radius (metres)
    pub radius: &'a [f64],
    /// Per feature, its corridors' width (metres)
    pub width: &'a [f64],
}

/// The volumes' polygons in longitudes and latitudes, each with its feature: what their mesh is made of and what
/// points are tested against
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shapes {
    /// The polygons
    pub polygons: Vec<Polygon>,
    /// The feature of each polygon
    pub feature: Vec<u32>,
}

impl Shapes {
    /// The polygons of `features`: theirs, their points' circles, their lines' corridors
    #[must_use]
    pub fn of(features: &VolumeFeatures) -> Self {
        let mut shapes = Self::default();
        let span = |start: &[u32], i: usize| start[i] as usize..start[i + 1] as usize;
        let of_feature = |values: &[f64], feature: u32| values.get(feature as usize).copied().unwrap_or(0.0).max(0.0);

        for (polygon, &feature) in features.polygon_feature.iter().enumerate() {
            let rings = span(features.polygon_start, polygon)
                .map(|ring| features.polygon_points[span(features.ring_start, ring)].to_vec())
                .collect();

            shapes.polygons.push(rings);
            shapes.feature.push(feature);
        }
        for (&point, &feature) in features.points.iter().zip(features.point_feature) {
            shapes
                .polygons
                .push(vec![circle(point, of_feature(features.radius, feature), CIRCLE_POINTS)]);
            shapes.feature.push(feature);
        }
        for (line, &feature) in features.line_feature.iter().enumerate() {
            let points = &features.line_points[span(features.line_start, line)];

            shapes
                .polygons
                .push(vec![corridor(points, of_feature(features.width, feature))]);
            shapes.feature.push(feature);
        }

        shapes
    }

    /// The polygons in Mercator, as the mesh takes them: the points of their rings, where each ring starts and each
    /// polygon (one more entry each)
    #[must_use]
    pub fn mercator(&self) -> (Vec<DVec2>, Vec<u32>, Vec<u32>) {
        let mut points = Vec::new();
        let mut ring_start = vec![0];
        let mut polygon_start = vec![0];

        for polygon in &self.polygons {
            for ring in polygon {
                points.extend(ring.iter().map(|p| mercator(p.x, p.y)));
                ring_start.push(points.len() as u32);
            }
            polygon_start.push(ring_start.len() as u32 - 1);
        }

        (points, ring_start, polygon_start)
    }

    /// The features whose polygons hold a point (longitude, latitude), each once, in their order
    #[must_use]
    pub fn holding(&self, p: DVec2) -> Vec<u32> {
        let mut found: Vec<u32> = self
            .polygons
            .iter()
            .zip(&self.feature)
            .filter(|(polygon, _)| holds(polygon, p))
            .map(|(_, &feature)| feature)
            .collect();

        found.sort_unstable();
        found.dedup();
        found
    }
}

/// A stretch of a track inside a volume: the feature, the track's first and last points in it
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stretch {
    /// The volume's feature
    pub feature: u32,
    /// The track's first point inside it
    pub from: u32,
    /// The track's last point inside it
    pub to: u32,
}

/// The stretches of a track inside volumes, in the order they start, from the features holding each of its points
#[must_use]
pub fn stretches(inside: &[Vec<u32>]) -> Vec<Stretch> {
    let mut stretches: Vec<Stretch> = Vec::new();
    // The stretch of each feature last opened, by its index in `stretches`
    let mut open: std::collections::HashMap<u32, usize> = std::collections::HashMap::new();

    for (i, features) in inside.iter().enumerate() {
        let i = i as u32;

        for &feature in features {
            match open.get(&feature) {
                Some(&at) if stretches[at].to + 1 == i => stretches[at].to = i,
                _ => {
                    open.insert(feature, stretches.len());
                    stretches.push(Stretch {
                        feature,
                        from: i,
                        to: i,
                    });
                }
            }
        }
    }

    stretches
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Metres between two points on the sphere
    fn metres(a: DVec2, b: DVec2) -> f64 {
        let (la, lb) = (a.y.to_radians(), b.y.to_radians());
        let h = ((lb - la) / 2.0).sin().powi(2) + la.cos() * lb.cos() * ((b.x - a.x).to_radians() / 2.0).sin().powi(2);

        2.0 * EARTH_RADIUS * h.sqrt().asin()
    }

    #[test]
    fn a_circle_is_at_its_radius_closed() {
        let center = DVec2::new(7.0, 45.0);
        let ring = circle(center, 5000.0, CIRCLE_POINTS);

        assert_eq!(ring.len(), CIRCLE_POINTS + 1);
        assert_eq!(ring.first(), ring.last());
        for p in &ring {
            assert!((metres(*p, center) - 5000.0).abs() < 1e-3);
        }
        assert_eq!(circle(DVec2::ZERO, 1000.0, 4).len(), 5);
    }

    #[test]
    fn a_corridor_is_its_width_across_round_at_its_ends() {
        let line = [DVec2::new(5.0, 45.0), DVec2::new(5.1, 45.0), DVec2::new(5.1, 45.1)];
        let ring = corridor(&line, 2000.0);

        assert!(
            (metres(ring[0], line[0]) - 1000.0).abs() < 1.0,
            "its sides 1 km from the line"
        );
        assert!((ring[0].y - 45.0).abs() > 0.008);
        assert!(ring.iter().map(|p| metres(*p, line[0])).fold(0.0, f64::max) > 990.0);
        assert_eq!(ring.first(), ring.last());
        assert_eq!(corridor(&line[..1], 2000.0).len(), CIRCLE_POINTS + 1);
    }

    #[test]
    fn a_polygon_holds_what_is_in_its_outline_out_of_its_holes() {
        let square = |w: f64, s: f64, e: f64, n: f64| {
            vec![
                DVec2::new(w, s),
                DVec2::new(e, s),
                DVec2::new(e, n),
                DVec2::new(w, n),
                DVec2::new(w, s),
            ]
        };
        let polygon = vec![square(5.0, 45.0, 6.0, 46.0), square(5.4, 45.4, 5.6, 45.6)];

        assert!(holds(&polygon, DVec2::new(5.2, 45.2)));
        assert!(!holds(&polygon, DVec2::new(5.5, 45.5)));
        assert!(!holds(&polygon, DVec2::new(7.0, 45.5)));
    }

    #[test]
    fn stretches_follow_the_points_held_in_the_order_they_start() {
        let inside = [vec![], vec![0], vec![0, 1], vec![1], vec![0]];

        assert_eq!(
            stretches(&inside),
            [
                Stretch {
                    feature: 0,
                    from: 1,
                    to: 2
                },
                Stretch {
                    feature: 1,
                    from: 2,
                    to: 3
                },
                Stretch {
                    feature: 0,
                    from: 4,
                    to: 4
                },
            ]
        );
    }
}
