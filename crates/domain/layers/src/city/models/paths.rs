//! Instances moving along paths (`ModelInstance.path`): where each stands at a time, between the points of its path
//! and their times, and its heading along the way (the bearing of the segment it is on, turned smoothly from the
//! last part of a segment into the first part of the next).

use glam::DVec3;
use isard_geodesy::crs::{longitude_near, wrap_degrees};

/// The share of a segment, at each of its ends, over which an instance turns between its bearing and the next or the
/// last segment's
const TURN: f64 = 0.15;

/// A path: its points (longitude, latitude in degrees, altitude in metres) at their times (ms, increasing)
#[derive(Clone, Debug, PartialEq)]
pub struct Path {
    times: Vec<f64>,
    points: Vec<DVec3>,
}

/// Where an instance stands on its path: longitude, latitude, altitude, and its heading (degrees from the north)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    /// Degrees
    pub lon: f64,
    /// Degrees
    pub lat: f64,
    /// Metres
    pub altitude: f64,
    /// Degrees, clockwise from the north
    pub heading: f64,
}

impl Path {
    /// The paths of the page's numbers: `times` and `points` (three numbers each) of every path in turn, `lengths` the
    /// points of each; the points of a path out of time order are left out, as those that are not numbers
    #[must_use]
    pub fn parse(times: &[f64], points: &[f64], lengths: &[u32]) -> Vec<Self> {
        let mut all = times.iter().zip(points.as_chunks::<3>().0);

        lengths
            .iter()
            .map(|&n| {
                let mut path = Self {
                    times: Vec::with_capacity(n as usize),
                    points: Vec::with_capacity(n as usize),
                };

                for (&t, &[lon, lat, altitude]) in all.by_ref().take(n as usize) {
                    let after = path.times.last().is_none_or(|&last| t >= last);

                    if after && [t, lon, lat, altitude].iter().all(|v| v.is_finite()) {
                        path.times.push(t);
                        path.points.push(DVec3::new(lon, lat, altitude));
                    }
                }

                path
            })
            .collect()
    }

    /// Where it stands at `time` (ms): at its first point before it starts, at its last after it ends; None for a path
    /// without points
    #[must_use]
    pub fn at(&self, time: f64) -> Option<Place> {
        let last = self.points.len().checked_sub(1)?;
        // The segment from point `k - 1` to point `k`, its start at or before `time`
        let k = self.times.partition_point(|&t| t <= time).clamp(1, last.max(1));
        let (a, b) = (self.points[k - 1], self.points[k.min(last)]);
        let (ta, tb) = (self.times[k - 1], self.times[k.min(last)]);
        let along = if tb > ta {
            ((time - ta) / (tb - ta)).clamp(0.0, 1.0)
        } else {
            1.0
        };
        // The short way round, across the antimeridian where it is shorter
        let p = a.lerp(b.with_x(longitude_near(b.x, a.x)), along);
        let here = self.bearing(k).unwrap_or(0.0);
        // Half the turn at the end of a segment, the other half at the start of the next: halfway at the point
        let heading = match (self.bearing(k + 1), self.bearing(k - 1)) {
            (Some(next), _) if along > 1.0 - TURN && k < last => {
                here + wrap_degrees(next - here) * (along - (1.0 - TURN)) / TURN * 0.5
            }
            (_, Some(before)) if along < TURN && k > 1 => {
                before + wrap_degrees(here - before) * (0.5 + along / TURN * 0.5)
            }
            _ => here,
        };

        Some(Place {
            lon: wrap_degrees(p.x),
            lat: p.y,
            altitude: p.z,
            heading: heading.rem_euclid(360.0),
        })
    }

    /// The bearing (degrees from the north) of the segment ending at point `k`, or of the nearest one before it that
    /// moves (an instance at a stop keeps its heading), else after it; None for a path that never moves
    fn bearing(&self, k: usize) -> Option<f64> {
        let moving = |k: usize| {
            let (a, b) = (self.points.get(k.checked_sub(1)?)?, self.points.get(k)?);
            let east = wrap_degrees(b.x - a.x) * a.y.to_radians().cos();
            let north = b.y - a.y;

            (east != 0.0 || north != 0.0).then(|| east.atan2(north).to_degrees())
        };

        (1..=k.min(self.points.len().saturating_sub(1)))
            .rev()
            .find_map(moving)
            .or_else(|| (k..self.points.len()).find_map(moving))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A path north, then east: three points at 0, 10 and 20 s
    fn north_then_east() -> Path {
        Path::parse(
            &[0.0, 10_000.0, 20_000.0],
            &[2.0, 48.0, 0.0, 2.0, 48.01, 10.0, 2.01, 48.01, 10.0],
            &[3],
        )
        .remove(0)
    }

    #[test]
    fn an_instance_between_its_points_at_their_times() {
        let path = north_then_east();
        let half = path.at(5_000.0).unwrap();

        assert!((half.lat - 48.005).abs() < 1e-9 && (half.lon - 2.0).abs() < 1e-9);
        assert!((half.altitude - 5.0).abs() < 1e-9);
        assert!(half.heading.abs() < 1e-6);
        // On the second segment, heading east
        assert!((path.at(15_000.0).unwrap().heading - 90.0).abs() < 1e-6);
        // Before it starts and after it ends: at its ends
        assert_eq!(path.at(-1.0).unwrap().lat, 48.0);
        assert!((path.at(99_000.0).unwrap().lon - 2.01).abs() < 1e-9);
    }

    #[test]
    fn a_path_across_the_antimeridian_takes_the_short_way() {
        let path = Path::parse(&[0.0, 10.0], &[179.0, 0.0, 0.0, -179.0, 0.0, 0.0], &[2]).remove(0);

        assert!((path.at(2.5).unwrap().lon - 179.5).abs() < 1e-9);
        assert!((path.at(7.5).unwrap().lon + 179.5).abs() < 1e-9);
        assert!((path.at(5.0).unwrap().heading - 90.0).abs() < 1e-9, "eastward");
    }

    #[test]
    fn it_turns_smoothly_into_the_next_segment() {
        let path = north_then_east();
        let before = path.at(8_000.0).unwrap().heading;
        let turning = path.at(9_500.0).unwrap().heading;
        let after = path.at(10_500.0).unwrap().heading;

        assert!(before.abs() < 1e-6);
        assert!(turning > 0.0 && turning < 45.0);
        assert!(after > 45.0 && after < 90.0);
        // Halfway at the point, from either side
        assert!((path.at(10_000.0).unwrap().heading - 45.0).abs() < 1e-6);
    }

    #[test]
    fn at_a_stop_it_keeps_its_heading_and_points_out_of_order_are_left_out() {
        // East, then a stop at the same place
        let path = Path::parse(
            &[0.0, 10.0, 20.0, 5.0],
            &[2.0, 48.0, 0.0, 2.01, 48.0, 0.0, 2.01, 48.0, 0.0, 9.0, 9.0, 0.0],
            &[4],
        )
        .remove(0);

        assert!((path.at(15.0).unwrap().heading - 90.0).abs() < 1e-6);
        assert_eq!(path.times.len(), 3);
        assert_eq!(Path::parse(&[], &[], &[0])[0].at(0.0), None);
    }
}
