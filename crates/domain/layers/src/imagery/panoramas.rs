//! The walk from panorama to panorama at street level (the iTowns immersive view, Mapillary's and Panoramax's arrows):
//! the panorama nearest to a point, the nearest one ahead of where the eye looks (or behind), the eye's height on one.
//! The page listens to the clicks, the wheel and the keys and asks these.

/// How far off where the eye looks a panorama counts as ahead (degrees)
const AHEAD_WITHIN: f64 = 60.0;

/// The eye's height above the ground on a panorama when the relief there is not known (metres)
const EYE_WITHOUT_GROUND: f64 = 2.5;

/// The eye's lowest height above the ground on a panorama (metres)
const LOWEST_EYE: f64 = 0.5;

/// The east and north offsets from `from` to `to` (longitude, latitude in degrees), in degrees of latitude: the
/// longitudes, the short way round (across 180° in Fiji), shrunk by the cosine of `from`'s latitude
fn offset(from: [f64; 2], to: [f64; 2]) -> (f64, f64) {
    let longitudes = (to[0] - from[0] + 180.0).rem_euclid(360.0) - 180.0;

    (longitudes * from[1].to_radians().cos(), to[1] - from[1])
}

/// The index of the panorama of `positions` (longitude, latitude each) nearest to `lon_lat`; none for none
#[must_use]
pub fn nearest(positions: &[[f64; 2]], lon_lat: [f64; 2]) -> Option<usize> {
    let squared = |p: &[f64; 2]| {
        let (east, north) = offset(lon_lat, *p);

        east * east + north * north
    };

    positions
        .iter()
        .enumerate()
        .filter(|(_, p)| squared(p).is_finite())
        .min_by(|(_, a), (_, b)| squared(a).total_cmp(&squared(b)))
        .map(|(i, _)| i)
}

/// The index of the nearest panorama of `positions` ahead of the eye on panorama `here`, looking at `bearing`
/// (degrees clockwise from north): within 60° of where it looks, or of behind it when not `forward`; none for none
#[must_use]
pub fn ahead(positions: &[[f64; 2]], here: usize, bearing: f64, forward: bool) -> Option<usize> {
    let from = *positions.get(here)?;
    let look = (bearing + if forward { 0.0 } else { 180.0 }).to_radians();

    positions
        .iter()
        .enumerate()
        .filter(|&(i, _)| i != here)
        .filter_map(|(i, p)| {
            let (east, north) = offset(from, *p);
            let distance = east.hypot(north);
            let along = east * look.sin() + north * look.cos();
            let off = (along / if distance == 0.0 { 1.0 } else { distance })
                .clamp(-1.0, 1.0)
                .acos();

            (off < AHEAD_WITHIN.to_radians()).then_some((i, distance))
        })
        .min_by(|(_, a), (_, b)| a.total_cmp(b))
        .map(|(i, _)| i)
}

/// The eye's height above the ground on a panorama standing at `height` (metres above the ellipsoid, as its cameras),
/// the relief at `ground` there: at the cameras, at least half a metre up; 2.5 m where the relief is not known
#[must_use]
pub fn eye_height(height: f64, ground: Option<f64>) -> f64 {
    ground.map_or(EYE_WITHOUT_GROUND, |ground| (height - ground).max(LOWEST_EYE))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Panoramas along a street going east at 45° north, 10 m apart, and one 10 m north of the first
    const STREET: [[f64; 2]; 4] = [[2.0, 45.0], [2.000_127, 45.0], [2.000_254, 45.0], [2.0, 45.000_09]];

    #[test]
    fn the_nearest_panorama_to_a_point() {
        assert_eq!(nearest(&STREET, [2.000_2, 45.000_01]), Some(2));
        assert_eq!(nearest(&STREET, [1.999_9, 45.000_08]), Some(3));
        assert_eq!(nearest(&[], [2.0, 45.0]), None);
    }

    #[test]
    fn a_street_goes_on_across_the_antimeridian() {
        // Taveuni, in Fiji: 10 m apart on both sides of 180°, and one 100 m west
        let street = [[179.999_95, -16.8], [-179.999_95, -16.8], [179.999, -16.8]];

        assert_eq!(nearest(&street, [-179.999_99, -16.8]), Some(1));
        assert_eq!(ahead(&street, 0, 90.0, true), Some(1));
        assert_eq!(ahead(&street, 1, 270.0, true), Some(0));
    }

    #[test]
    fn the_nearest_one_ahead_or_behind_where_the_eye_looks() {
        // Looking east from the first: the second; looking north: the one north of it; looking west, behind: the second
        assert_eq!(ahead(&STREET, 0, 90.0, true), Some(1));
        assert_eq!(ahead(&STREET, 0, 10.0, true), Some(3));
        assert_eq!(ahead(&STREET, 0, 270.0, false), Some(1));
        // Looking south from the first: none within 60°
        assert_eq!(ahead(&STREET, 0, 180.0, true), None);
        assert_eq!(ahead(&STREET, 9, 90.0, true), None);
    }

    #[test]
    fn the_eye_at_the_cameras_above_the_ground() {
        assert!((eye_height(47.0, Some(44.5)) - 2.5).abs() < 1e-12);
        assert!((eye_height(44.0, Some(44.5)) - 0.5).abs() < 1e-12);
        assert!((eye_height(47.0, None) - 2.5).abs() < 1e-12);
    }
}
