//! Where the sun stands in the sky: its azimuth and altitude at a place and time, from its ecliptic position (the
//! low-precision formulas of the Astronomical Almanac: within 0.05° of NREL's Solar Position Algorithm from 1950 to
//! 2050, far finer than a shadow needs; `tests/sun.rs`), and how dark the night is under it.

/// The sun in the sky at a place: degrees
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SunPosition {
    /// Degrees clockwise from north, in [0, 360)
    pub azimuth: f64,
    /// Degrees above the horizon (negative under it)
    pub altitude: f64,
}

/// The sun's position at `lon`, `lat` (degrees) at `time` (milliseconds since 1970, UTC)
#[must_use]
pub fn position(time: f64, lon: f64, lat: f64) -> SunPosition {
    // Days since J2000.0 (noon on the 1st of January 2000, UTC)
    let days = time / 86_400_000.0 - 10_957.5;
    // The US Naval Observatory's formulas for an approximate sun (its page `sun_approx`)
    let mean_anomaly = (357.529 + 0.985_600_28 * days).to_radians();
    let mean_longitude = 280.459 + 0.985_647_36 * days;
    let ecliptic_longitude =
        (mean_longitude + 1.915 * mean_anomaly.sin() + 0.02 * (2.0 * mean_anomaly).sin()).to_radians();
    let obliquity = (23.439 - 0.000_000_36 * days).to_radians();
    let right_ascension = (obliquity.cos() * ecliptic_longitude.sin()).atan2(ecliptic_longitude.cos());
    let declination = (obliquity.sin() * ecliptic_longitude.sin()).asin();
    // Its hour angle at the place, from the mean sidereal time at Greenwich (degrees)
    let sidereal = 280.460_618_37 + 360.985_647_366_29 * days;
    let hour_angle = (sidereal + lon).to_radians() - right_ascension;
    let phi = lat.to_radians();
    let altitude = (phi.sin() * declination.sin() + phi.cos() * declination.cos() * hour_angle.cos()).asin();
    let azimuth = (-hour_angle.sin()).atan2(declination.tan() * phi.cos() - phi.sin() * hour_angle.cos());

    SunPosition {
        azimuth: azimuth.to_degrees().rem_euclid(360.0),
        altitude: altitude.to_degrees(),
    }
}

/// How dark the night is under a sun at `altitude` (degrees): 0 by day, 1 at night, the twilight from 6° above the
/// horizon to 6° under it, smoothly. The end is civil twilight's; the start, before the sun sets, is isard's own
#[must_use]
pub fn night(altitude: f64) -> f64 {
    let dusk = ((6.0 - altitude) / 12.0).clamp(0.0, 1.0);

    dusk * dusk * (3.0 - 2.0 * dusk)
}

/// The sun as the map's `setSun` sets it: at a date, at the map's time, or placed by hand, with how dark its shadows
/// and the night are when given
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sun {
    /// The time it stands at (milliseconds since 1970); none: now, unless placed by hand or following the clock
    pub date: Option<f64>,
    /// At the map's time, following its clock, rather than at `date`
    pub clock: bool,
    /// Placed by hand: its azimuth and altitude (degrees)
    pub placed: Option<SunPosition>,
    /// How dark the shadows are, 0 to 1 (default 0.35)
    pub opacity: Option<f64>,
    /// How dark the night is, 0 to 1 (default from the sun's altitude, `night`)
    pub night: Option<f64>,
}

/// What the renderer is given of the sun: where it stands, how dark its shadows are and how dark the night is
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sunlight {
    /// Where it stands
    pub position: SunPosition,
    /// 0 to 1, fading as the night falls
    pub shadows: f64,
    /// 0 by day, 1 at night
    pub night: f64,
}

/// The shadows' opacity when the sun does not say it
pub const SHADOWS_OPACITY: f64 = 0.35;

impl Sun {
    /// Its light over `lon`, `lat` (degrees), the map's time `time` and the page's `now` (milliseconds since 1970);
    /// without `shadows` (a low quality) its light and the night stay, its shadows go
    #[must_use]
    pub fn light(&self, time: f64, now: f64, lon: f64, lat: f64, shadows: bool) -> Sunlight {
        let position = self.placed.unwrap_or_else(|| {
            let at = if self.clock { time } else { self.date.unwrap_or(now) };

            self::position(at, lon, lat)
        });
        let night = self.night.unwrap_or_else(|| night(position.altitude)).clamp(0.0, 1.0);
        let opacity = self.opacity.unwrap_or(SHADOWS_OPACITY).clamp(0.0, 1.0);

        Sunlight {
            position,
            shadows: if shadows { opacity * (1.0 - night) } else { 0.0 },
            night,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shadows_fade_with_the_night_and_go_at_a_low_quality() {
        let placed = |altitude| Sun {
            placed: Some(SunPosition {
                azimuth: 180.0,
                altitude,
            }),
            ..Sun::default()
        };
        let day = placed(40.0).light(0.0, 0.0, 0.0, 0.0, true);

        assert_eq!((day.shadows, day.night), (0.35, 0.0));
        assert_eq!(placed(-10.0).light(0.0, 0.0, 0.0, 0.0, true).shadows, 0.0);
        assert_eq!(placed(40.0).light(0.0, 0.0, 0.0, 0.0, false).shadows, 0.0);
    }

    #[test]
    fn the_sun_following_the_clock_stands_at_the_maps_time() {
        let noon = 1_782_043_200_000.0;
        let sun = Sun {
            clock: true,
            date: Some(0.0),
            ..Sun::default()
        };

        assert_eq!(
            sun.light(noon, 0.0, 2.35, 48.85, true).position,
            position(noon, 2.35, 48.85)
        );
    }

    /// 21 June 2026 at 11:50 UTC, Paris's solar noon
    const PARIS_NOON: f64 = 1_782_042_600_000.0;

    #[test]
    fn the_sun_at_paris_s_solstice_noon_is_high_and_due_south() {
        let sun = position(PARIS_NOON, 2.35, 48.85);

        // 90 - 48.85 + 23.44
        assert!((sun.altitude - 64.6).abs() < 0.1, "{sun:?}");
        assert!((sun.azimuth - 180.0).abs() < 2.0, "{sun:?}");
    }

    #[test]
    fn the_night_falls_through_the_twilight() {
        assert!(night(6.0).abs() < f64::EPSILON);
        assert!((night(0.0) - 0.5).abs() < f64::EPSILON);
        assert!((night(-6.0) - 1.0).abs() < f64::EPSILON);
        assert!((night(-40.0) - 1.0).abs() < f64::EPSILON);
    }
}
