//! What the engines' point cloud layers share apart from the GPU: the style the page sets, the rate of the requests
//! (a token bucket), the grids that position a node's points and the nodes placed by the page's CRS (its inverse
//! projection given), the GPU memory budget, the range of the intensities

use crate::copc::Hierarchy;
use crate::frame::Grid;
use glam::DVec3;
use isard_geodesy::body as geodesy;
use isard_geodesy::geoid;
use isard_graphic_engine::renderer::meshes::vertices::points::{INTENSITY, STRIDE};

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

/// Nodes along a side of the grid of a square of `side` metres: a node every 125 m at most (the interpolation then
/// within a millimetre), 2 to 9
#[must_use]
pub fn grid_side(side: f64) -> usize {
    ((side / 125.0).ceil() as usize + 1).clamp(2, 9)
}

/// What a CRS gives of its units: the ground of its altitudes, the metres of a unit of z, and of x and y (measured on
/// the projection at the cloud's center); and the metres the page raises the cloud by
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Units {
    /// Altitudes above the geoid (IGN69): raised by the RAF20 geoid height to ellipsoidal heights
    pub geoid: bool,
    /// Metres of a unit of z
    pub vertical: f64,
    /// Metres of a unit of x and y
    pub metres: f64,
    /// Metres added to every altitude once in metres (`verticalOffset`): a scan not georeferenced set on the ground
    pub offset: f64,
}

impl Units {
    /// The ground of the altitudes (the geoid, or the ellipsoid) under a longitude and latitude, raised by `offset`
    #[must_use]
    pub fn ground(&self, lon: f64, lat: f64) -> f64 {
        let geoid = if self.geoid { geoid::height(lon, lat) } else { 0.0 };

        geoid + self.offset
    }
}

/// The grid positioning a node's points, its anchor (the center of its cube), the vertical there and the altitude of
/// the anchor; `inverse` the CRS's x, y pairs to longitudes, latitudes (degrees)
///
/// # Errors
///
/// When `inverse` fails
pub fn node_grid(
    hierarchy: &Hierarchy,
    node: usize,
    units: &Units,
    inverse: impl Fn(&[f64]) -> Result<Vec<f64>, String>,
) -> Result<(Grid, DVec3, DVec3, f64), String> {
    let (min, side) = hierarchy.nodes[node].key.cube(&hierarchy.info);
    let nodes_per_side = grid_side(side * units.metres);
    let (lo, hi) = ([min[0], min[1]], [min[0] + side, min[1] + side]);
    let nodes = Grid::nodes(lo, hi, nodes_per_side);
    let mut xy: Vec<f64> = nodes.iter().flatten().copied().collect();

    xy.extend([min[0] + side / 2.0, min[1] + side / 2.0]);

    let lonlat = inverse(&xy)?;
    let (pairs, center) = lonlat.as_chunks::<2>().0.split_at(nodes_per_side * nodes_per_side);
    let [lon, lat] = center[0];
    let base = (min[2] + side / 2.0) * units.vertical;
    let anchor = geodesy::to_ecef(lon, lat, units.ground(lon, lat) + base);
    let up = geodesy::enu(lon, lat)[2];
    let grid = Grid {
        min: lo,
        max: hi,
        side: nodes_per_side,
        vertical_scale: units.vertical,
        base: pairs
            .iter()
            .map(|&[lon, lat]| geodesy::to_ecef(lon, lat, units.ground(lon, lat)) - anchor)
            .collect(),
        up: pairs.iter().map(|&[lon, lat]| geodesy::enu(lon, lat)[2]).collect(),
    };

    Ok((grid, anchor, up, base))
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
    if nodes.is_empty() {
        return Ok(());
    }

    let centers: Vec<[f64; 3]> = nodes.iter().map(|&i| hierarchy.center(i)).collect();
    let xy: Vec<f64> = centers.iter().flat_map(|c| [c[0], c[1]]).collect();
    let lonlat = inverse(&xy)?;

    for ((&node, center), &[lon, lat]) in nodes.iter().zip(&centers).zip(lonlat.as_chunks::<2>().0) {
        let height = units.ground(lon, lat) + center[2] * units.vertical;

        hierarchy.place(node, DVec3::new(lon, lat, height), units.metres, units.vertical);
    }

    Ok(())
}

/// The 2nd and 98th percentiles of the intensities of vertices (to 16 units): the range the intensities are mapped on
#[must_use]
pub fn intensity_range(vertices: &[u8]) -> Option<[f64; 2]> {
    let mut histogram = vec![0u32; 4096];
    let mut count = 0u32;

    for v in vertices.as_chunks::<STRIDE>().0 {
        histogram[usize::from(u16::from_le_bytes([v[INTENSITY], v[INTENSITY + 1]]) >> 4)] += 1;
        count += 1;
    }
    if count == 0 {
        return None;
    }

    let at = |q: f64| {
        let target = (f64::from(count - 1) * q).round() as u32;
        let mut seen = 0;
        let bin = histogram.iter().position(|&n| {
            seen += n;

            seen > target
        });

        f64::from(bin.unwrap_or(0) as u32 * 16)
    };
    let (lo, hi) = (at(0.02), at(0.98));

    Some([lo, if hi > lo { hi } else { lo + 16.0 }])
}

/// The metres of a unit of a cloud's CRS: the distance between the octree's center and a point a half side east of it
/// (`inverse`: x, y pairs of the CRS to longitudes and latitudes), divided by the half side
///
/// # Errors
///
/// The inverse's, or a CRS that does not place the points (a distance that is not a positive number)
pub fn unit_metres(
    info: &crate::copc::Info,
    inverse: impl Fn(&[f64]) -> Result<Vec<f64>, String>,
) -> Result<f64, String> {
    let [cx, cy, _] = info.center;
    let lonlat = inverse(&[cx, cy, cx + info.halfsize, cy])?;
    let [lon0, lat0, lon1, lat1] = lonlat[..] else {
        return Err("the CRS's inverse gave no positions".into());
    };
    let metres = isard_geodesy::body::to_ecef(lon0, lat0, 0.0).distance(isard_geodesy::body::to_ecef(lon1, lat1, 0.0))
        / info.halfsize;

    if metres.is_finite() && metres > 0.0 {
        Ok(metres)
    } else {
        Err("the CRS does not place the points".into())
    }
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

    #[test]
    fn an_offset_raises_the_ground_of_the_altitudes() {
        let units = |geoid, offset| Units {
            geoid,
            vertical: 1.0,
            metres: 1.0,
            offset,
        };
        let (lon, lat) = (2.329, 48.8634);

        assert_eq!(units(false, 0.0).ground(lon, lat), 0.0);
        assert_eq!(units(false, -2.5).ground(lon, lat), -2.5);
        // Over the geoid: its height, then the offset
        let geoid = units(true, 0.0).ground(lon, lat);

        assert!(geoid > 40.0 && geoid < 50.0, "{geoid}");
        assert!((units(true, -2.5).ground(lon, lat) - (geoid - 2.5)).abs() < 1e-9);
    }

    #[test]
    fn grids_get_a_node_every_125_metres() {
        assert_eq!(grid_side(10.0), 2);
        assert_eq!(grid_side(250.0), 3);
        assert_eq!(grid_side(1000.0), 9);
        assert_eq!(grid_side(50_000.0), 9);
    }

    #[test]
    fn intensities_range_over_their_bulk() {
        let mut v = Vec::new();

        for i in 0..1000u16 {
            let mut vertex = [0u8; STRIDE];

            vertex[INTENSITY..INTENSITY + 2].copy_from_slice(&(if i == 999 { 60_000 } else { i }).to_le_bytes());
            v.extend(vertex);
        }

        let [lo, hi] = intensity_range(&v).unwrap();

        assert!((lo - 16.0).abs() < 1.0 && (hi - 976.0).abs() < 1.0, "{lo} {hi}");
        assert_eq!(intensity_range(&[]), None);
        assert_eq!(intensity_range(&[0; STRIDE]), Some([0.0, 16.0]));
    }
}
