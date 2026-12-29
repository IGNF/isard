//! Domain · widgets — the coordinates control's text: a position written in a CRS, in UTM or in MGRS, as the control
//! shows it and as a click copies it; does not project the position (the CRS's conversion does) nor draw the control.
//!
//! It shows the numbers the French way (`48,8500`) whatever the page's language, and copies them with a point, for a
//! program to read.

use isard_geodesy::coordinate_text::{french, plain};
use isard_geodesy::mgrs::{to_mgrs, to_utm, utm_text};

/// MGRS digits the control writes: 5 each, a square of a metre
const MGRS_DIGITS: u32 = 5;
/// What the control shows where a position has no text (UTM's and MGRS's polar caps, a projection's infinities)
const NO_POSITION: &str = "–";

/// What the coordinates control writes for a position: the text it shows, and the one a click copies (empty: none)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CoordinatesText {
    /// What the control shows: `Lambert-93 X 652 000  Y 6 862 000`
    pub shown: String,
    /// What a click copies: `652000 6862000`; empty where there is no position
    pub copied: String,
}

impl CoordinatesText {
    /// A position in a CRS, after the CRS's `label` if one: `X 652 000  Y 6 862 000` (`x`, `y` in the CRS's unit), or
    /// `lon 2,352222  lat 48,856614` if `geographic` (`x`, `y` longitude and latitude). Shown in French, copied plain
    /// (`652000 6862000`), with `decimals` decimals each
    #[must_use]
    pub fn of_xy(label: &str, geographic: bool, x: f64, y: f64, decimals: u32) -> Self {
        let prefix = if label.is_empty() {
            String::new()
        } else {
            format!("{label} ")
        };

        if !(x.is_finite() && y.is_finite()) {
            return Self::none(&prefix);
        }

        let (x_name, y_name) = if geographic { ("lon", "lat") } else { ("X", "Y") };

        Self {
            shown: format!(
                "{prefix}{x_name} {}  {y_name} {}",
                french(x, decimals),
                french(y, decimals)
            ),
            copied: format!("{} {}", plain(x, decimals), plain(y, decimals)),
        }
    }

    /// A position in UTM: `UTM 31N 448252 5411954`; `UTM –` out of 80° S to 84° N
    #[must_use]
    pub fn of_utm(lon: f64, lat: f64) -> Self {
        match to_utm(lon, lat, None) {
            Ok(utm) => Self::named("UTM", utm_text(&utm)),
            Err(_) => Self::none("UTM "),
        }
    }

    /// A position in MGRS to the metre: `MGRS 31U DQ 48252 11954`; `MGRS –` out of 80° S to 84° N
    #[must_use]
    pub fn of_mgrs(lon: f64, lat: f64) -> Self {
        match to_mgrs(lon, lat, MGRS_DIGITS) {
            Ok(text) => Self::named("MGRS", text),
            Err(_) => Self::none("MGRS "),
        }
    }

    /// A text shown after the system's name, copied alone
    fn named(system: &str, text: String) -> Self {
        Self {
            shown: format!("{system} {text}"),
            copied: text,
        }
    }

    /// No position: a dash shown after `prefix`, nothing to copy
    fn none(prefix: &str) -> Self {
        Self {
            shown: format!("{prefix}{NO_POSITION}"),
            copied: String::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_projected_position_after_its_crs_name() {
        let text = CoordinatesText::of_xy("Lambert-93", false, 652_000.4, 6_862_000.0, 0);

        assert_eq!(text.shown, "Lambert-93 X 652\u{202f}000  Y 6\u{202f}862\u{202f}000");
        assert_eq!(text.copied, "652000 6862000");
    }

    #[test]
    fn longitude_and_latitude_without_a_name() {
        let text = CoordinatesText::of_xy("", true, 2.352_222, 48.856_614, 6);

        assert_eq!(text.shown, "lon 2,352222  lat 48,856614");
        assert_eq!(text.copied, "2.352222 48.856614");
    }

    #[test]
    fn no_position_where_the_projection_gives_none() {
        let text = CoordinatesText::of_xy("Web Mercator", false, 0.0, f64::INFINITY, 0);

        assert_eq!(text.shown, "Web Mercator –");
        assert_eq!(text.copied, "");
    }

    #[test]
    fn utm_and_mgrs_and_their_polar_caps() {
        assert_eq!(CoordinatesText::of_utm(2.29, 48.86).shown, "UTM 31N 447924 5412136");
        assert_eq!(CoordinatesText::of_mgrs(2.29, 48.86).copied, "31U DQ 47923 12135");
        assert_eq!(CoordinatesText::of_mgrs(0.0, 85.0).shown, "MGRS –");
        assert_eq!(CoordinatesText::of_utm(0.0, -81.0).copied, "");
    }
}
