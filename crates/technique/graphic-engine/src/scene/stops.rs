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

    /// Zoom stops (`[zoom, value]` in increasing zooms, linear between them): up to four kept, the last repeated;
    /// more resampled at four zooms over their range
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
            let ([z0, v0], [z1, v1]) = (stops[k], stops[k + 1]);

            v0 + (v1 - v0) * (zoom - z0) / (z1 - z0).max(1e-9)
        }
        None => stops[stops.len() - 1][1],
    }
}
