//! The scale of a view as a map shows it: the round length a scale bar or a grid's spacing takes for some metres.
//! The scale bar (`isard-widgets`) and the coordinate grids (`isard-layers`) both read it here, the crate they share.

use glam::DVec2;

/// A length rounded down to 1, 2 or 5 times a power of ten: the scale bar's lengths, a coordinate grid's steps
#[must_use]
pub fn round_length(metres: f64) -> f64 {
    let power = 10f64.powi(metres.log10().floor() as i32);
    let step = [5.0, 2.0, 1.0]
        .into_iter()
        .find(|step| step * power <= metres)
        .unwrap_or(1.0);

    step * power
}

/// Metres between two points of the ground (degrees), along the sphere of a body of `radius` metres, by the haversine
/// formula
#[must_use]
pub fn ground_distance(from: DVec2, to: DVec2, radius: f64) -> f64 {
    let half = ((to - from) / 2.0).map(|degrees| degrees.to_radians().sin().powi(2));
    let haversine = half.y + from.y.to_radians().cos() * to.y.to_radians().cos() * half.x;

    2.0 * radius * haversine.sqrt().min(1.0).asin()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_length_rounds_down_to_one_two_or_five_times_a_power_of_ten() {
        assert_eq!(
            [1.0, 7.0, 97.0, 150.0, 250.0, 1500.0, 1999.0, 0.3, 0.7].map(round_length),
            [1.0, 5.0, 50.0, 100.0, 200.0, 1000.0, 1000.0, 0.2, 0.5]
        );
    }
}
