//! The camera's flights: an ease from one camera to another (`easeTo`) and a flight that zooms out on its way and back
//! in (`flyTo`, van Wijk and Nuij's optimal path, as `MapLibre`'s), each a function of the time. The navigation holds
//! the running one and places the camera where it is at each frame's time (`Navigation::advance_flight`).

use super::requests::EASE_MS;
use crate::camera::{Pose, TILE_SIZE};
use glam::DVec2;
use isard_geodesy::crs::{lon_lat, longitude_near, mercator};

/// The progress of a flight against its time, both from 0 to 1
#[derive(Clone, Debug, PartialEq)]
pub enum Easing {
    /// Cubic ease-out, 1 - (1 - t)³: the ease's default
    EaseOut,
    /// `MapLibre`'s default, the cubic Bézier (0.25, 0.1, 0.25, 1): the flight's default
    Bezier,
    /// The application's own, sampled at even times from 0 to 1 (at least two values), straight between them
    Sampled(Box<[f64]>),
}

impl Easing {
    /// The progress at time `t` (0 to 1)
    #[must_use]
    pub fn at(&self, t: f64) -> f64 {
        match self {
            Self::EaseOut => 1.0 - (1.0 - t).powi(3),
            Self::Bezier => bezier(t),
            Self::Sampled(values) if values.len() >= 2 => {
                let last = values.len() - 1;
                let at = t.clamp(0.0, 1.0) * last as f64;
                let i = (at.floor() as usize).min(last - 1);

                values[i] + (values[i + 1] - values[i]) * (at - i as f64)
            }
            Self::Sampled(_) => t,
        }
    }
}

/// The cubic Bézier (0.25, 0.1, 0.25, 1) at time `t`: its curve parameter found by Newton's method, then its progress
fn bezier(t: f64) -> f64 {
    if t <= 0.0 || t >= 1.0 {
        return t.clamp(0.0, 1.0);
    }

    let (x1, y1, x2, y2) = (0.25, 0.1, 0.25, 1.0);
    let curve = |u: f64, a: f64, b: f64| 3.0 * a * u * (1.0 - u).powi(2) + 3.0 * b * u * u * (1.0 - u) + u.powi(3);
    let mut u = t;

    for _ in 0..8 {
        let x = curve(u, x1, x2) - t;
        let slope = 3.0 * x1 * (1.0 - u).powi(2) + 6.0 * (x2 - x1) * u * (1.0 - u) + 3.0 * (1.0 - x2) * u * u;

        if x.abs() < 1e-6 || slope == 0.0 {
            break;
        }
        u = (u - x / slope).clamp(0.0, 1.0);
    }

    curve(u, y1, y2)
}

/// How a flight goes (`Flight::fly`): how far it zooms out on its way (`MapLibre`'s `curve`), its average speed
/// (`MapLibre`'s `speed`), its duration (ms) if given instead, its easing
#[derive(Clone, Debug, PartialEq)]
pub struct FlyOptions {
    /// How far it zooms out on its way (`MapLibre`'s `curve`, its ρ); the default's unless above 0
    pub curve: f64,
    /// Average speed, as `MapLibre`'s `speed`: `speed` × `curve` screens per second; the default's unless above 0
    pub speed: f64,
    /// Its duration (ms) instead of one from its speed
    pub duration: Option<f64>,
    /// Its progress over time
    pub easing: Easing,
}

impl Default for FlyOptions {
    /// `MapLibre`'s: curve 1.42, speed 1.2 (about 1.7 screens per second), the Bézier easing
    fn default() -> Self {
        Self {
            curve: 1.42,
            speed: 1.2,
            duration: None,
            easing: Easing::Bezier,
        }
    }
}

/// A flight's way over the ground and in zoom, after van Wijk and Nuij ("Smooth and efficient zooming and panning",
/// 2003): the view's width `w` and the distance `u` along the way as functions of the path's length `s`
#[derive(Clone, Debug, PartialEq)]
struct Curve {
    /// The start in Mercator, and the move to the destination the short way (across the antimeridian if shorter)
    start: DVec2,
    shift: DVec2,
    /// `curve`, and the path's start parameter `r0`
    rho: f64,
    r0: f64,
    /// The start's view width (CSS pixels) and the distance to cover (pixels at the start's zoom)
    w0: f64,
    u1: f64,
    /// The destination's view width
    w1: f64,
    /// No move on the ground (or nearly): a plain zoom
    still: bool,
}

impl Curve {
    /// The view's width at length `s`, as a part of the start's
    fn width(&self, s: f64) -> f64 {
        if self.still {
            let sign = if self.w1 < self.w0 { -1.0 } else { 1.0 };

            (sign * self.rho * s).exp()
        } else {
            self.r0.cosh() / (self.r0 + self.rho * s).cosh()
        }
    }

    /// The part of the way covered at length `s`
    fn along(&self, s: f64) -> f64 {
        if self.still {
            return 0.0;
        }

        let rho2 = self.rho * self.rho;

        self.w0 * (self.r0.cosh() * (self.r0 + self.rho * s).tanh() - self.r0.sinh()) / rho2 / self.u1
    }
}

/// How the camera moves between the two poses
#[derive(Clone, Debug, PartialEq)]
enum Way {
    /// Each value mixed by the progress
    Ease,
    /// Along a van Wijk and Nuij curve, over its length
    Fly { curve: Curve, length: f64 },
}

/// A camera moving from one pose to another over a time
#[derive(Clone, Debug, PartialEq)]
pub struct Flight {
    from: Pose,
    to: Pose,
    /// When it starts and how long it lasts (ms)
    start: f64,
    duration: f64,
    /// The bearing's change, the shortest way round (degrees)
    turn: f64,
    easing: Easing,
    way: Way,
}

impl Flight {
    /// An ease from `from` to `to`, starting at `start` and lasting `duration` (ms), each value mixed by the easing's
    /// progress, the bearing turning and the longitude going the shortest way round (across the antimeridian if
    /// shorter)
    #[must_use]
    pub fn ease(from: Pose, to: Pose, start: f64, duration: f64, easing: Easing) -> Self {
        let lon = longitude_near(to.lon, from.lon);

        Self {
            from,
            to: Pose { lon, ..to },
            start,
            duration,
            turn: shortest_turn(from.bearing, to.bearing),
            easing,
            way: Way::Ease,
        }
    }

    /// A flight from `from` to `to`, starting at `start`, that zooms out on its way and back in: long moves stay
    /// readable. `viewport`: the larger side of the view (CSS pixels). Pitch and bearing follow the progress
    #[must_use]
    pub fn fly(from: Pose, to: Pose, viewport: f64, start: f64, options: FlyOptions) -> Self {
        let FlyOptions {
            curve,
            speed,
            duration,
            easing,
        } = options;
        let default = FlyOptions::default();
        let rho = if curve > 0.0 { curve } else { default.curve };
        let speed = if speed > 0.0 { speed } else { default.speed };
        let (m0, m1) = (mercator(from.lon, from.lat), mercator(to.lon, to.lat));
        // Across the antimeridian, the short way
        let shift = DVec2::new(m1.x - m0.x - (m1.x - m0.x).round(), m1.y - m0.y);
        // In pixels at the start's zoom
        let u1 = shift.length() * TILE_SIZE * from.zoom.exp2();
        let w0 = viewport.max(1.0);
        let w1 = w0 / (to.zoom - from.zoom).exp2();
        let rho2 = rho * rho;
        let r = |end: bool| {
            let (sign, w) = if end { (-1.0, w1) } else { (1.0, w0) };
            let b = (w1 * w1 - w0 * w0 + sign * rho2 * rho2 * u1 * u1) / (2.0 * w * rho2 * u1);

            ((b * b + 1.0).sqrt() - b).ln()
        };
        let still = u1 < 1e-6 || !r(false).is_finite() || !r(true).is_finite();
        let r0 = if still { 0.0 } else { r(false) };
        let length = if still {
            (w1 / w0).ln().abs() / rho
        } else {
            (r(true) - r0) / rho
        };
        let curve = Curve {
            start: m0,
            shift,
            rho,
            r0,
            w0,
            u1,
            w1,
            still,
        };

        // Nothing to fly over: the turn alone, as long as an ease (`MapLibre`'s `flyTo` calls its `easeTo` then)
        let turns_alone = still && (to.zoom - from.zoom).abs() < 1e-6;
        let natural = if turns_alone { EASE_MS } else { 1000.0 * length / speed };

        Self {
            from,
            to,
            start,
            duration: duration.unwrap_or(natural),
            turn: shortest_turn(from.bearing, to.bearing),
            easing,
            way: Way::Fly { curve, length },
        }
    }

    /// Where it ends
    #[must_use]
    pub fn destination(&self) -> Pose {
        self.to
    }

    /// The camera at time `now` (ms), and whether the flight goes on after it
    #[must_use]
    pub fn at(&self, now: f64) -> (Pose, bool) {
        let t = if self.duration > 0.0 {
            ((now - self.start) / self.duration).min(1.0)
        } else {
            1.0
        };
        let k = self.easing.at(t);
        let mix = |a: f64, b: f64| a + (b - a) * k;
        let (from, to) = (self.from, self.to);
        let (lon, lat, zoom) = match &self.way {
            Way::Ease => (mix(from.lon, to.lon), mix(from.lat, to.lat), mix(from.zoom, to.zoom)),
            Way::Fly { curve, length } => {
                let s = k * length;
                let (u, zoom) = if t >= 1.0 {
                    (1.0, to.zoom)
                } else {
                    (curve.along(s), from.zoom + (1.0 / curve.width(s)).log2())
                };
                let lon_lat = lon_lat(curve.start + curve.shift * u);

                (lon_lat.x, lon_lat.y, zoom)
            }
        };
        let pose = Pose {
            lon,
            lat,
            zoom,
            pitch: mix(from.pitch, to.pitch),
            bearing: from.bearing + self.turn * k,
        };

        (pose, t < 1.0)
    }
}

/// The turn from bearing `from` to `to` the shortest way round (degrees, -180 to 180)
fn shortest_turn(from: f64, to: f64) -> f64 {
    (to - from + 540.0).rem_euclid(360.0) - 180.0
}

#[cfg(test)]
mod tests {
    use super::*;

    const PARIS: Pose = Pose {
        lon: 2.35,
        lat: 48.85,
        zoom: 13.0,
        pitch: 50.0,
        bearing: 0.0,
    };

    #[test]
    fn a_sampled_easing_is_straight_between_its_samples() {
        let easing = Easing::Sampled([0.0, 0.5, 1.0].into());

        assert!((easing.at(0.25) - 0.25).abs() < 1e-12);
        assert!((easing.at(1.0) - 1.0).abs() < 1e-12);
    }

    #[test]
    fn an_ease_crosses_the_antimeridian_the_short_way() {
        for (from, to) in [(179.0, -179.0), (-179.0, 179.0)] {
            let at = |lon: f64| Pose { lon, ..PARIS };
            let ease = Flight::ease(at(from), at(to), 0.0, 100.0, Easing::Sampled([0.0, 1.0].into()));

            // Half way, 1° from each
            assert!((ease.at(50.0).0.lon.abs() - 180.0).abs() < 1e-9, "{:?}", ease.at(50.0));
            // At its end, the longitude asked or its copy a turn away
            assert!(
                ((ease.at(100.0).0.lon - to) % 360.0).abs() < 1e-9,
                "{:?}",
                ease.at(100.0)
            );
        }
    }

    #[test]
    fn a_speed_or_a_curve_not_above_zero_flies_at_the_default_one() {
        let to = Pose { lon: 5.37, ..PARIS };
        let flight = |curve: f64, speed: f64| {
            let options = FlyOptions {
                curve,
                speed,
                ..FlyOptions::default()
            };

            Flight::fly(PARIS, to, 800.0, 0.0, options)
        };
        let default = flight(1.42, 1.2);

        assert!(default.at(10.0).1);
        for (curve, speed) in [(1.42, 0.0), (1.42, -1.0), (0.0, 1.2), (f64::NAN, f64::NAN)] {
            assert_eq!(flight(curve, speed), default, "{curve} {speed}");
        }
    }

    #[test]
    fn a_flight_between_equal_zooms_is_the_symmetric_curve_of_the_paper() {
        const VIEWPORT: f64 = 800.0;

        // Along the equator, its start 10 screens from its end. With w0 = w1, b = ρ² u1 / (2 w0) and r1 = -r0 = asinh
        // b: the length is 2 asinh(b) / ρ, and half-way the view is cosh(r0) = √(1 + b²) times wider
        let u1 = 10.0 * VIEWPORT;
        let start = Pose {
            lon: 0.0,
            lat: 0.0,
            ..PARIS
        };
        let to = Pose {
            lon: 360.0 * u1 / (TILE_SIZE * PARIS.zoom.exp2()),
            ..start
        };
        let options = FlyOptions {
            curve: 1.42,
            speed: 1.2,
            duration: None,
            easing: Easing::Sampled([0.0, 1.0].into()),
        };
        let flight = Flight::fly(start, to, VIEWPORT, 0.0, options);
        let b = 1.42_f64.powi(2) * u1 / (2.0 * VIEWPORT);
        let duration = 1000.0 * 2.0 * b.asinh() / 1.42 / 1.2;
        let half_way = flight.at(duration / 2.0).0;

        assert!(flight.at(duration - 0.01).1 && !flight.at(duration + 0.01).1);
        assert!((half_way.lon - to.lon / 2.0).abs() < 1e-9, "{half_way:?}");
        assert!(
            (start.zoom - half_way.zoom - b.hypot(1.0).log2()).abs() < 1e-9,
            "{half_way:?}"
        );
    }

    #[test]
    fn a_flight_without_duration_ends_on_its_destination() {
        let to = Pose { zoom: 15.0, ..PARIS };
        let flight = Flight::fly(
            PARIS,
            to,
            800.0,
            0.0,
            FlyOptions {
                duration: Some(0.0),
                ..FlyOptions::default()
            },
        );

        let (pose, flying) = flight.at(0.0);

        assert!(!flying);
        assert!((pose.zoom - 15.0).abs() < 1e-12 && (pose.lon - 2.35).abs() < 1e-9);
    }
}
