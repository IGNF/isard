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
    let d = time / 86_400_000.0 - 10_957.5;
    let g = (357.529 + 0.985_600_28 * d).to_radians();
    let q = 280.459 + 0.985_647_36 * d;
    // Its ecliptic longitude, the obliquity of the ecliptic, then its right ascension and declination
    let l = (q + 1.915 * g.sin() + 0.02 * (2.0 * g).sin()).to_radians();
    let e = (23.439 - 0.000_000_36 * d).to_radians();
    let right_ascension = (e.cos() * l.sin()).atan2(l.cos());
    let declination = (e.sin() * l.sin()).asin();
    // Its hour angle at the place, from the sidereal time at Greenwich
    let sidereal = 280.460_618_37 + 360.985_647_366_29 * d;
    let h = (sidereal + lon).to_radians() - right_ascension;
    let phi = lat.to_radians();
    let altitude = (phi.sin() * declination.sin() + phi.cos() * declination.cos() * h.cos()).asin();
    let azimuth = (-h.sin()).atan2(declination.tan() * phi.cos() - phi.sin() * h.cos());

    SunPosition {
        azimuth: azimuth.to_degrees().rem_euclid(360.0),
        altitude: altitude.to_degrees(),
    }
}

/// How dark the night is under a sun at `altitude` (degrees): 0 by day, 1 at night, the twilight from 6° above the
/// horizon to 6° under it, smoothly
#[must_use]
pub fn night(altitude: f64) -> f64 {
    let dusk = ((6.0 - altitude) / 12.0).clamp(0.0, 1.0);

    dusk * dusk * (3.0 - 2.0 * dusk)
}

#[cfg(test)]
mod tests {
    use super::*;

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
