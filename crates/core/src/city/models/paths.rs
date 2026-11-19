//! Instances moving along paths (`ModelInstance.path`): where each stands at a time, between the points of its path
//! and their times, and its heading along the way (the bearing of the segment it is on, turned smoothly from the
//! last part of a segment into the first part of the next).

use glam::DVec3;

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
        let p = a.lerp(b, along);
        let here = self.bearing(k).unwrap_or(0.0);
        // Half the turn at the end of a segment, the other half at the start of the next: halfway at the point
        let heading = match (self.bearing(k + 1), self.bearing(k - 1)) {
            (Some(next), _) if along > 1.0 - TURN && k < last => {
                here + wrap(next - here) * (along - (1.0 - TURN)) / TURN * 0.5
            }
            (_, Some(before)) if along < TURN && k > 1 => before + wrap(here - before) * (0.5 + along / TURN * 0.5),
            _ => here,
        };

        Some(Place {
            lon: p.x,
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
            let east = (b.x - a.x) * a.y.to_radians().cos();
            let north = b.y - a.y;

            (east != 0.0 || north != 0.0).then(|| east.atan2(north).to_degrees())
        };

        (1..=k.min(self.points.len().saturating_sub(1)))
            .rev()
            .find_map(moving)
            .or_else(|| (k..self.points.len()).find_map(moving))
    }
}

/// An angle (degrees) between -180 and 180
fn wrap(degrees: f64) -> f64 {
    (degrees + 180.0).rem_euclid(360.0) - 180.0
}

#[cfg(test)]
mod tests;
