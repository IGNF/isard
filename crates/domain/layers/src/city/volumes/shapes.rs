//! The volumes' shapes, in longitudes and latitudes: a feature's polygons as they are, its points as circles of a
//! radius, its lines as corridors of a width (their sides offset and mitered, their ends round); and which of them hold
//! a point, which stretches of a track they hold.

use glam::DVec2;
use isard_geodesy::body::Body;
use isard_geodesy::crs::{longitude_near, mercator};

/// Points of a circle
pub const CIRCLE_POINTS: usize = 72;

/// Points of a corridor's round end
const CAP_POINTS: usize = 12;

/// A polygon: its outline, then its holes, each a closed ring of longitudes and latitudes
pub type Polygon = Vec<Vec<DVec2>>;

/// The point `distance` metres from `from` (longitude, latitude) towards `bearing` (radians from north), on `body`'s
/// sphere (its mean radius)
#[must_use]
pub fn destination(body: &Body, from: DVec2, distance: f64, bearing: f64) -> DVec2 {
    let d = distance / body.mean_radius();
    let (lat, lon) = (from.y.to_radians(), from.x.to_radians());
    let lat2 = (lat.sin() * d.cos() + lat.cos() * d.sin() * bearing.cos()).asin();
    let lon2 = lon + (bearing.sin() * d.sin() * lat.cos()).atan2(d.cos() - lat.sin() * lat2.sin());

    DVec2::new(lon2.to_degrees(), lat2.to_degrees())
}

/// A closed ring of `points` points round `center` at `radius` metres on `body`, the first one north of it
#[must_use]
pub fn circle(body: &Body, center: DVec2, radius: f64, points: usize) -> Vec<DVec2> {
    let mut ring: Vec<DVec2> = (0..points)
        .map(|i| destination(body, center, radius, std::f64::consts::TAU * i as f64 / points as f64))
        .collect();

    ring.push(ring.first().copied().unwrap_or(center));
    ring
}

/// A line's corridor `width` metres across on `body`, a closed ring: its sides offset and joined (mitered, beveled
/// where the miter would pass twice the half width), its ends round; each point's offset laid out in metres east and
/// north of it, at its own latitude. A point repeated in a row counts once. A single point: its circle
#[must_use]
pub fn corridor(body: &Body, line: &[DVec2], width: f64) -> Vec<DVec2> {
    let half = width / 2.0;
    let mut line = line.to_vec();

    // The short way round, across the antimeridian where it is shorter
    for i in 1..line.len() {
        line[i].x = longitude_near(line[i].x, line[i - 1].x);
    }
    line.dedup();

    let (first, last) = match line.as_slice() {
        [] => return Vec::new(),
        &[only] => return circle(body, only, half, CIRCLE_POINTS),
        &[first, .., last] => (first, last),
    };
    let metres_per_degree = body.mean_radius() * 1f64.to_radians();
    // Metres east and north in a degree at `p`
    let scale = |p: DVec2| DVec2::new(p.y.to_radians().cos().max(1e-6), 1.0) * metres_per_degree;
    // The way from `a` to `b` as it runs at `p`, one of them
    let direction = |a: DVec2, b: DVec2, p: DVec2| ((b - a) * scale(p)).normalize_or_zero();
    let moved = |p: DVec2, metres: DVec2| p + metres / scale(p);
    let end = line.len() - 1;
    // The points of one side (`side`: 1 on the left, -1 on the right), from the first point to the last
    let side = |side: f64| -> Vec<DVec2> {
        line.iter()
            .enumerate()
            .flat_map(|(i, &p)| {
                let into = i.max(1);
                let out = i.min(end - 1);
                let before = direction(line[into - 1], line[into], p);
                let after = direction(line[out], line[out + 1], p);
                let normal = DVec2::new(-(before.y + after.y), before.x + after.x).normalize_or_zero();
                let cos = normal.x * -before.y + normal.y * before.x;

                if cos < 0.5 {
                    // A bevel, a corner square to each segment: a capped miter would come closer than the half width
                    vec![
                        moved(p, side * half * before.perp()),
                        moved(p, side * half * after.perp()),
                    ]
                } else {
                    vec![moved(p, side * normal * half / cos)]
                }
            })
            .collect()
    };
    // A round end at `p`, from the left side to the right, facing `towards`
    let cap = |p: DVec2, towards: DVec2| -> Vec<DVec2> {
        (1..CAP_POINTS)
            .map(|i| {
                let angle = std::f64::consts::FRAC_PI_2 - std::f64::consts::PI * i as f64 / CAP_POINTS as f64;
                let (sin, cos) = angle.sin_cos();

                moved(
                    p,
                    half * DVec2::new(towards.x * cos - towards.y * sin, towards.y * cos + towards.x * sin),
                )
            })
            .collect()
    };
    let mut right = side(-1.0);

    right.reverse();

    let mut ring = side(1.0);

    ring.extend(cap(last, direction(line[end - 1], last, last)));
    ring.extend(right);
    ring.extend(cap(first, direction(line[1], first, first)));
    ring.push(ring[0]);
    ring
}

/// Whether a ring goes round a point (degrees), counting its turns (the winding number): a corridor that crosses itself
/// or comes back on its way still holds what it covers twice, which counting the edges crossed would leave out
fn ring_holds(ring: &[DVec2], p: DVec2) -> bool {
    let ends = ring.iter().zip(ring.iter().cycle().skip(1));
    let turns: i32 = ends
        .map(|(&a, &b)| {
            // Above 0: `p` on the left of the edge
            let side = (b - a).perp_dot(p - a);

            if a.y <= p.y && b.y > p.y && side > 0.0 {
                1
            } else if a.y > p.y && b.y <= p.y && side < 0.0 {
                -1
            } else {
                0
            }
        })
        .sum();

    turns != 0
}

/// Whether a polygon holds a point: inside its outline, out of its holes; the point looked for a turn away too, as a
/// circle across the antimeridian goes past 180° (one round a pole is not a ring of the map, and holds nothing right)
#[must_use]
pub fn holds(polygon: &Polygon, p: DVec2) -> bool {
    let Some((outline, holes)) = polygon.split_first() else {
        return false;
    };

    [0.0, 360.0, -360.0]
        .map(|turn| p + DVec2::new(turn, 0.0))
        .iter()
        .any(|&p| ring_holds(outline, p) && !holes.iter().any(|hole| ring_holds(hole, p)))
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
    /// The polygons of `features`: theirs, their points' circles, their lines' corridors, in metres of `body`
    #[must_use]
    pub fn of(body: &Body, features: &VolumeFeatures) -> Self {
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
            shapes.polygons.push(vec![circle(
                body,
                point,
                of_feature(features.radius, feature),
                CIRCLE_POINTS,
            )]);
            shapes.feature.push(feature);
        }
        for (line, &feature) in features.line_feature.iter().enumerate() {
            let points = &features.line_points[span(features.line_start, line)];

            shapes
                .polygons
                .push(vec![corridor(body, points, of_feature(features.width, feature))]);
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

        2.0 * Body::EARTH.mean_radius() * h.sqrt().asin()
    }

    #[test]
    fn a_circle_is_laid_out_on_the_map_s_body() {
        // A degree of the Moon's meridian (a sphere of 1 737 400 m): 30 323.35 m
        let north = destination(&Body::MOON, DVec2::ZERO, 30_323.35, 0.0);

        assert!((north.y - 1.0).abs() < 1e-6, "{north}");
        assert!((Body::EARTH.mean_radius() - 6_371_008.8).abs() < 0.1);
    }

    #[test]
    fn a_corridor_holds_what_it_covers_twice() {
        let point = DVec2::new;
        let holds_at = |line: &[DVec2], p: DVec2| holds(&vec![corridor(&Body::EARTH, line, 1000.0)], p);
        let out_and_back = [point(0.0, 45.0), point(0.1, 45.0), point(0.0, 45.0)];
        let crossing = [
            point(0.0, 45.0),
            point(0.1, 45.0),
            point(0.1, 45.05),
            point(0.05, 45.05),
            point(0.05, 44.95),
        ];

        assert!(holds_at(&out_and_back, point(0.05, 45.001)));
        // 400 m aside, 800 m before it turns back
        assert!(holds_at(&out_and_back, point(0.09, 45.0036)));
        assert!(holds_at(&out_and_back, point(0.09, 44.9964)));
        assert!(holds_at(&crossing, point(0.05, 45.0)));
        assert!(!holds_at(&crossing, point(0.075, 45.025)), "the middle of the loop");
    }

    #[test]
    fn a_corridor_crosses_the_antimeridian_the_short_way() {
        let ring = corridor(
            &Body::EARTH,
            &[DVec2::new(179.95, 0.0), DVec2::new(-179.95, 0.0)],
            1000.0,
        );

        assert!(holds(&vec![ring.clone()], DVec2::new(180.0, 0.0)));
        assert!(!holds(&vec![ring], DVec2::ZERO));
    }

    #[test]
    fn a_circle_is_at_its_radius_closed() {
        let center = DVec2::new(7.0, 45.0);
        let ring = circle(&Body::EARTH, center, 5000.0, CIRCLE_POINTS);

        assert_eq!(ring.len(), CIRCLE_POINTS + 1);
        assert_eq!(ring.first(), ring.last());
        for p in &ring {
            assert!((metres(*p, center) - 5000.0).abs() < 1e-3);
        }
        assert_eq!(circle(&Body::EARTH, DVec2::ZERO, 1000.0, 4).len(), 5);
    }

    #[test]
    fn a_corridor_is_its_width_across_round_at_its_ends() {
        let line = [DVec2::new(5.0, 45.0), DVec2::new(5.1, 45.0), DVec2::new(5.1, 45.1)];
        let ring = corridor(&Body::EARTH, &line, 2000.0);

        assert!(
            (metres(ring[0], line[0]) - 1000.0).abs() < 1.0,
            "its sides 1 km from the line"
        );
        assert!((ring[0].y - 45.0).abs() > 0.008);
        assert!(ring.iter().map(|p| metres(*p, line[0])).fold(0.0, f64::max) > 990.0);
        assert_eq!(ring.first(), ring.last());
        assert_eq!(corridor(&Body::EARTH, &line[..1], 2000.0).len(), CIRCLE_POINTS + 1);
    }

    #[test]
    fn a_point_repeated_in_a_line_changes_nothing() {
        let (a, b, c) = (DVec2::new(5.0, 45.0), DVec2::new(5.1, 45.0), DVec2::new(5.1, 45.1));

        assert_eq!(
            corridor(&Body::EARTH, &[a, a, b, b, b, c, c], 2000.0),
            corridor(&Body::EARTH, &[a, b, c], 2000.0)
        );
        assert_eq!(
            corridor(&Body::EARTH, &[a, a], 2000.0),
            circle(&Body::EARTH, a, 1000.0, CIRCLE_POINTS)
        );
    }

    #[test]
    fn a_corridor_keeps_its_width_far_from_its_first_point() {
        // Due north from the equator to 60°, where a degree of longitude is half as long
        let line = [DVec2::new(5.0, 0.0), DVec2::new(5.0, 60.0)];
        let ring = corridor(&Body::EARTH, &line, 2000.0);

        for at in line {
            let across = ring
                .iter()
                .filter(|p| (p.y - at.y).abs() < 1e-9)
                .map(|p| metres(*p, at));

            assert!((across.fold(0.0, f64::max) - 1000.0).abs() < 1.0);
        }
    }

    #[test]
    fn a_circle_across_the_antimeridian_holds_the_points_on_both_sides() {
        let circle = vec![circle(&Body::EARTH, DVec2::new(179.9, 0.0), 100_000.0, CIRCLE_POINTS)];

        assert!(holds(&circle, DVec2::new(179.5, 0.0)));
        assert!(holds(&circle, DVec2::new(-179.9, 0.0)));
        assert!(!holds(&circle, DVec2::new(-178.0, 0.0)));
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
