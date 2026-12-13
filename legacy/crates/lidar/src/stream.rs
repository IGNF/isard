//! What the engines' point cloud layers share apart from the GPU: the style the page sets, the rate of the requests
//! (a token bucket), and the octree's nodes placed and given their grids by the page's CRS (its inverse projection
//! given), through `isard_layers::lidar::frame`

use crate::copc::Hierarchy;
use glam::DVec3;
use isard_layers::lidar::frame::{self, PositionGrid, Units};

/// What a point cloud is colored by
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorBy {
    /// The points' own colors
    Rgb = 0,
    /// The class palette (ASPRS classes)
    Classification = 1,
    /// The altitude through the ramp
    Elevation = 2,
    /// The intensity, in grey (within the style's range)
    Intensity = 3,
}

impl ColorBy {
    /// From the page's number (1 class, 2 elevation, 3 intensity); anything else: RGB
    #[must_use]
    pub fn from_number(n: f64) -> Self {
        match n as i32 {
            1 => Self::Classification,
            2 => Self::Elevation,
            3 => Self::Intensity,
            _ => Self::Rgb,
        }
    }
}

/// The style of a point cloud, from the page (`setPointCloudStyle`)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Style {
    /// None: by RGB when the file has colors, else by class
    pub color_by: Option<ColorBy>,
    /// CSS pixels: the size, or the smallest with `adaptive`
    pub size: f64,
    /// CSS pixels: the largest with `adaptive`
    pub max_size: f64,
    /// Sizes following the spacing of the points (from `size` to `max_size`), else fixed at `size`
    pub adaptive: bool,
    /// Discs rather than squares
    pub round: bool,
    /// Eye-Dome Lighting: strength (0: off) and radius (CSS pixels)
    pub edl: (f64, f64),
    /// Altitudes mapped onto the ramp: NaN for the file's (the header's z)
    pub elevation: [f64; 2],
    /// Intensities mapped onto the ramp: NaN for the file's (the root's intensities)
    pub intensity: [f64; 2],
    /// Spacing of the points (CSS pixels) above which a node is refined
    pub max_error: f64,
    /// Points selected at most (the GPU memory kept: the map's budget)
    pub budget: u64,
    /// Requests a second at most, 0 for no limit
    pub rate: f64,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            color_by: None,
            size: 2.0,
            max_size: 4.0,
            adaptive: true,
            round: true,
            edl: (0.0, 1.4),
            elevation: [f64::NAN; 2],
            intensity: [f64::NAN; 2],
            max_error: 1.5,
            budget: 3_000_000,
            rate: 0.0,
        }
    }
}

impl Style {
    /// The style of the page's numbers: color by (-1 auto, then `ColorBy`), size, max size, adaptive (0, 1), round
    /// (0, 1), EDL strength and radius, elevation min and max, intensity min and max (NaN: the file's), max screen
    /// space error, point budget, requests a second; a number missing or out of its range keeps the default
    #[must_use]
    pub fn parse(numbers: &[f64]) -> Self {
        let defaults = Self::default();
        let at = |i: usize| numbers.get(i).copied().unwrap_or(f64::NAN);
        let positive = |i: usize, default: f64| Some(at(i)).filter(|v| v.is_finite() && *v > 0.0).unwrap_or(default);

        Self {
            color_by: Some(at(0)).filter(|v| *v >= 0.0).map(ColorBy::from_number),
            size: positive(1, defaults.size).min(64.0),
            max_size: positive(2, defaults.max_size).min(64.0),
            adaptive: at(3) != 0.0,
            round: at(4) != 0.0,
            edl: (
                Some(at(5)).filter(|v| v.is_finite() && *v >= 0.0).unwrap_or(0.0),
                positive(6, defaults.edl.1).min(8.0),
            ),
            elevation: [at(7), at(8)],
            intensity: [at(9), at(10)],
            max_error: positive(11, defaults.max_error),
            budget: positive(12, defaults.budget as f64).min(1e9) as u64,
            rate: Some(at(13)).filter(|v| v.is_finite() && *v > 0.0).unwrap_or(0.0),
        }
    }
}

/// A token bucket: `rate` requests a second at most, a second's worth at once
#[derive(Clone, Copy, Debug, Default)]
pub struct Bucket {
    tokens: f64,
    /// When the tokens were last counted (ms)
    at: f64,
}

impl Bucket {
    /// Takes a token at `now` (ms), false if there is none left; no limit when `rate` is 0
    pub fn take(&mut self, rate: f64, now: f64) -> bool {
        if rate <= 0.0 {
            return true;
        }

        let elapsed = (now - self.at).max(0.0) / 1000.0;

        self.tokens = (self.tokens + elapsed * rate).min(rate.max(1.0));
        self.at = now;

        if self.tokens >= 1.0 {
            self.tokens -= 1.0;

            true
        } else {
            false
        }
    }
}

/// The grid positioning a node's points, its anchor (the center of its cube), the vertical there and the altitude of
/// the anchor (`frame::node_grid` over the node's cube); `inverse` the CRS's x, y pairs to longitudes, latitudes
///
/// # Errors
///
/// When `inverse` fails
pub fn node_grid(
    hierarchy: &Hierarchy,
    node: usize,
    units: &Units,
    inverse: impl Fn(&[f64]) -> Result<Vec<f64>, String>,
) -> Result<(PositionGrid, DVec3, DVec3, f64), String> {
    frame::node_grid(hierarchy.nodes[node].key.cube(&hierarchy.info), units, inverse)
}

/// Places nodes: the longitude, latitude and ellipsoidal height of their centers, from the CRS (`inverse`, as
/// `node_grid`'s)
///
/// # Errors
///
/// When `inverse` fails
pub fn place(
    hierarchy: &mut Hierarchy,
    nodes: &[usize],
    units: &Units,
    inverse: impl Fn(&[f64]) -> Result<Vec<f64>, String>,
) -> Result<(), String> {
    let centers: Vec<[f64; 3]> = nodes.iter().map(|&i| hierarchy.center(i)).collect();
    let geodetic = frame::geodetic(&centers, units, inverse)?;

    for (&node, position) in nodes.iter().zip(geodetic) {
        hierarchy.place(node, position, units.metres, units.vertical);
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn styles_take_the_page_s_numbers() {
        let s = Style::parse(&[
            2.0,
            3.0,
            10.0,
            0.0,
            1.0,
            1.5,
            2.0,
            30.0,
            90.0,
            f64::NAN,
            f64::NAN,
            4.0,
            1e6,
            8.0,
        ]);

        assert_eq!(s.color_by, Some(ColorBy::Elevation));
        assert_eq!((s.size, s.max_size, s.adaptive, s.round), (3.0, 10.0, false, true));
        assert_eq!(s.edl, (1.5, 2.0));
        assert_eq!(s.elevation, [30.0, 90.0]);
        assert!(s.intensity[0].is_nan());
        assert_eq!((s.max_error, s.budget, s.rate), (4.0, 1_000_000, 8.0));

        // Nothing given, or out of range: the defaults
        let d = Style::parse(&[
            -1.0,
            -2.0,
            f64::NAN,
            1.0,
            1.0,
            -1.0,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            -5.0,
            -1.0,
        ]);

        assert_eq!(d.color_by, None);
        assert_eq!(
            (d.size, d.max_size, d.edl, d.max_error, d.budget, d.rate),
            (2.0, 4.0, (0.0, 1.4), 1.5, 3_000_000, 0.0)
        );
        assert_eq!(Style::parse(&[]).budget, 3_000_000);
    }

    #[test]
    fn the_bucket_holds_requests_to_their_rate() {
        let mut b = Bucket::default();
        // A second's worth at once, then one every 125 ms at 8 a second
        let first: usize = (0..20).filter(|_| b.take(8.0, 1000.0)).count();

        assert_eq!(first, 8);
        assert!(!b.take(8.0, 1100.0));
        assert!(b.take(8.0, 1130.0));
        assert!(!b.take(8.0, 1130.0));
        // No limit
        assert!((0..100).all(|_| b.take(0.0, 0.0)));
    }
}
