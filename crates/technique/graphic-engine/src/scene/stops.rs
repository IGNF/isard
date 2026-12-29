//! Zoom stops: a size that follows the zoom, linear between a few zooms, as the features' tables hold it for the
//! shaders.

/// A size following the zoom: four zooms, then the value at each, linear between them (the shaders' `stops`)
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stops {
    /// Increasing zooms
    pub zooms: [f32; 4],
    /// The value at each
    pub values: [f32; 4],
}

impl Stops {
    /// The same value at every zoom; 0 for a value that is not a number
    #[must_use]
    pub fn constant(value: f64) -> Self {
        let value = if value.is_finite() { value as f32 } else { 0.0 };

        Self {
            zooms: [0.0; 4],
            values: [value; 4],
        }
    }

    /// Zoom stops (`[zoom, value]` in increasing zooms, linear between them): up to four kept, the last repeated.
    ///
    /// The shaders hold four stops, so more are resampled at four zooms spread evenly over their range: between them,
    /// the size is not that of the stops given. MapLibre differs: it evaluates every stop (its style specification's
    /// `interpolate` expression)
    #[must_use]
    pub fn of(stops: &[[f64; 2]]) -> Self {
        let resampled: Vec<[f64; 2]>;
        let stops = if stops.len() > 4 {
            let (first, last) = (stops[0][0], stops[stops.len() - 1][0]);

            resampled = (0..4)
                .map(|k| {
                    let zoom = first + (last - first) * f64::from(k) / 3.0;

                    [zoom, value_at(stops, zoom)]
                })
                .collect();
            &resampled
        } else {
            stops
        };
        let at = |k: usize| {
            stops
                .get(k.min(stops.len().saturating_sub(1)))
                .copied()
                .unwrap_or_default()
        };

        Self {
            zooms: [0, 1, 2, 3].map(|k| at(k)[0] as f32),
            values: [0, 1, 2, 3].map(|k| at(k)[1] as f32),
        }
    }

    /// As the eight floats of a feature's table (zooms, then values)
    #[must_use]
    pub fn floats(self) -> [f32; 8] {
        let [z0, z1, z2, z3] = self.zooms;
        let [v0, v1, v2, v3] = self.values;

        [z0, z1, z2, z3, v0, v1, v2, v3]
    }
}

/// The value of zoom stops at a zoom: linear between two, the first before them, the last past them, 0 without any
#[must_use]
pub fn value_at(stops: &[[f64; 2]], zoom: f64) -> f64 {
    let Some(&[first_zoom, first_value]) = stops.first() else {
        return 0.0;
    };

    if zoom <= first_zoom {
        return first_value;
    }

    match stops.iter().skip(1).position(|s| zoom <= s[0]) {
        Some(k) => {
            // Never a division by 0: `zoom` is past the first of these stops, and not past the second
            let ([z0, v0], [z1, v1]) = (stops[k], stops[k + 1]);

            v0 + (v1 - v0) * (zoom - z0) / (z1 - z0)
        }
        None => stops[stops.len() - 1][1],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STOPS: [[f64; 2]; 3] = [[10.0, 1.0], [12.0, 5.0], [16.0, 7.0]];

    #[test]
    fn a_value_is_linear_between_two_stops_and_constant_past_the_ends() {
        let at = |zoom: f64| value_at(&STOPS, zoom);

        assert_eq!([at(3.0), at(10.0)], [1.0, 1.0]);
        assert_eq!([at(11.0), at(12.0), at(13.0)], [3.0, 5.0, 5.5]);
        assert_eq!([at(16.0), at(20.0)], [7.0, 7.0]);
        assert_eq!(value_at(&[], 11.0), 0.0);
    }

    #[test]
    fn two_stops_at_the_same_zoom_are_a_step() {
        let step = [[10.0, 1.0], [12.0, 1.0], [12.0, 5.0], [14.0, 5.0]];

        assert_eq!([12.0, 12.000_001].map(|zoom| value_at(&step, zoom)), [1.0, 5.0]);
        // At the first zoom too
        assert_eq!(
            [10.0, 10.5].map(|zoom| value_at(&[[10.0, 1.0], [10.0, 5.0]], zoom)),
            [1.0, 5.0]
        );
    }

    #[test]
    fn up_to_four_stops_are_kept_the_last_repeated() {
        assert_eq!(
            Stops::of(&STOPS),
            Stops {
                zooms: [10.0, 12.0, 16.0, 16.0],
                values: [1.0, 5.0, 7.0, 7.0],
            }
        );
        assert_eq!(Stops::of(&[]), Stops::constant(0.0));
    }

    #[test]
    fn more_than_four_stops_are_resampled_at_four_zooms_over_their_range() {
        // Zooms 0, 3, 6 and 9 of a peak at zoom 1, which none of them sees
        let peak = [[0.0, 0.0], [1.0, 9.0], [2.0, 0.0], [6.0, 4.0], [9.0, 10.0]];

        assert_eq!(
            Stops::of(&peak),
            Stops {
                zooms: [0.0, 3.0, 6.0, 9.0],
                values: [0.0, 1.0, 4.0, 10.0],
            }
        );
    }
}
