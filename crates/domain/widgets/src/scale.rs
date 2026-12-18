//! Domain · widgets — the scale bar: the round length it shows for the metres a pixel covers, its width and its text;
//! does not know how the bar is drawn.

use isard_map::camera::scale::round_length;

/// What a scale bar shows: a round length and the width it takes on the screen
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScaleBar {
    /// Metres, 1, 2 or 5 times a power of ten
    pub length: f64,
    /// CSS pixels, at most the bar's longest
    pub width: f64,
}

impl ScaleBar {
    /// The longest round length that fits in `max_width` pixels where a pixel covers `metres_per_pixel`; none where
    /// the view sees no ground (no metres per pixel, or not positive)
    #[must_use]
    pub fn fit(metres_per_pixel: f64, max_width: f64) -> Option<Self> {
        if !(metres_per_pixel > 0.0 && metres_per_pixel.is_finite()) {
            return None;
        }

        let length = round_length(metres_per_pixel * max_width);

        Some(Self {
            length,
            width: (length / metres_per_pixel).round(),
        })
    }
}

/// A length as the bar writes it: metres under 1 km (`500 m`, `0.5 m`), kilometres from there (`2 km`), six decimals
/// at most. Written from integers: the map module carries no float formatting, which would weigh some 10 KB on it
#[must_use]
pub fn length_label(metres: f64) -> String {
    if metres >= 1000.0 {
        format!("{} km", decimal(metres / 1000.0))
    } else {
        format!("{} m", decimal(metres))
    }
}

/// A positive number with a decimal point, its trailing zeros dropped (`2`, `0.25`), rounded to millionths
fn decimal(value: f64) -> String {
    let millionths = (value * 1e6).round() as u64;
    let whole = millionths / 1_000_000;
    let fraction = format!("{:06}", millionths % 1_000_000);
    let fraction = fraction.trim_end_matches('0');

    if fraction.is_empty() {
        whole.to_string()
    } else {
        format!("{whole}.{fraction}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bar_takes_the_longest_round_length_that_fits() {
        assert_eq!(
            ScaleBar::fit(0.3, 100.0),
            Some(ScaleBar {
                length: 20.0,
                width: 67.0
            })
        );
        assert_eq!(
            ScaleBar::fit(150.0, 100.0),
            Some(ScaleBar {
                length: 10_000.0,
                width: 67.0
            })
        );
    }

    #[test]
    fn no_bar_where_the_view_sees_no_ground() {
        assert_eq!(ScaleBar::fit(f64::NAN, 100.0), None);
        assert_eq!(ScaleBar::fit(0.0, 100.0), None);
        assert_eq!(ScaleBar::fit(f64::INFINITY, 100.0), None);
    }

    #[test]
    fn lengths_are_written_in_metres_then_kilometres() {
        assert_eq!(length_label(500.0), "500 m");
        assert_eq!(length_label(0.5), "0.5 m");
        assert_eq!(length_label(2000.0), "2 km");
        assert_eq!(length_label(1_000_000.0), "1000 km");
        assert_eq!(length_label(0.05), "0.05 m");
        assert_eq!(length_label(2500.0), "2.5 km");
    }
}
