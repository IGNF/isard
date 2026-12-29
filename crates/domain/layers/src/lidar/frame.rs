//! Domain · lidar — from the coordinates of a point cloud's file to ECEF; does not know the file's format or how the
//! points are drawn. A grid of positions over a node's square, each computed exactly by the reader (the CRS's inverse
//! projection, the geoid, the ellipsoid), interpolated between for each point, within a millimetre of the exact
//! position. A bilinear cell of side h falls h²/4R short of the ellipsoid at its middle: under a millimetre up to 150 m,
//! 26 m at the 26 km of the cells of a cloud 200 km wide. So a small square (a kilometre or less) is interpolated
//! linearly, a larger one cubically, whose error goes with h⁴/R³ (a tenth of a millimetre at 26 km); the geoid's bends
//! shorter than a cell are smoothed. The CRS stays the page's (any projection of proj4), the points are decoded in the
//! workers.

use glam::DVec3;
use isard_geodesy::body as geodesy;
use isard_geodesy::geoid;

use crate::lidar::copc::Info;

/// Metres between the nodes of a small square's grid at most
const CELL: f64 = 125.0;
/// Nodes along a side of a grid at most: a square of a kilometre, `CELL` apart
pub const MAX_SIDE: usize = 9;
/// The widest cell (metres) interpolated linearly: past it, 0.9 mm off at its middle and more. Above `CELL`, for a
/// kilometre of a CRS whose metre is not quite one on the ground
const LINEAR_CELL: f64 = 150.0;

/// A grid of positions over a square of the CRS: at each of its `side × side` nodes, the ECEF position of the ground
/// (relative to the anchor, the height of the geoid there when the altitudes are above it) and the vertical. A point
/// is at `base(x, y) + z × vertical_scale × up(x, y)`
#[derive(Clone, Debug, PartialEq)]
pub struct PositionGrid {
    /// Minimum corner of the square (CRS units)
    pub min: [f64; 2],
    /// Maximum corner of the square (CRS units)
    pub max: [f64; 2],
    /// Nodes along a side, 2 to `MAX_SIDE`
    pub side: usize,
    /// Interpolated cubically between its nodes, 4 a side at least; else linearly
    pub cubic: bool,
    /// Metres of a unit of z
    pub vertical_scale: f64,
    /// ECEF offset of the ground from the anchor at each node, row after row (y), x along each
    pub base: Vec<DVec3>,
    /// Unit vertical (ECEF) at each node, in the order of `base`
    pub up: Vec<DVec3>,
}

/// Numbers of a grid before its nodes: the corners, the side, the vertical scale, whether it is cubic
const HEAD: usize = 7;

impl PositionGrid {
    /// The grid in the numbers the worker gets: min x, min y, max x, max y, side, vertical scale, 1 when it is cubic,
    /// then base and up of each node (6 numbers)
    #[must_use]
    pub fn numbers(&self) -> Vec<f64> {
        let mut out = vec![
            self.min[0],
            self.min[1],
            self.max[0],
            self.max[1],
            self.side as f64,
            self.vertical_scale,
            f64::from(u8::from(self.cubic)),
        ];

        for (b, u) in self.base.iter().zip(&self.up) {
            out.extend(b.to_array());
            out.extend(u.to_array());
        }

        out
    }

    /// The grid of `numbers`; an error unless they hold a whole grid of finite numbers
    ///
    /// # Errors
    ///
    /// "bad point cloud grid" when the numbers are fewer than the head, the side is not a whole number from 2
    /// to `MAX_SIDE` (from 4 when cubic), the nodes are not `side × side × 6` numbers, a number is not finite or the box
    /// is empty
    pub fn parse(numbers: &[f64]) -> Result<Self, String> {
        let bad = || "bad point cloud grid".to_owned();
        let [x0, y0, x1, y1, side, vertical_scale, cubic] =
            numbers.get(..HEAD).ok_or_else(bad)?.try_into().map_err(|_| bad())?;

        if !(2.0..=MAX_SIDE as f64).contains(&side) || side.fract() != 0.0 {
            return Err(bad());
        }

        let side = side as usize;
        let cubic = cubic != 0.0;

        if cubic && side < 4 {
            return Err(bad());
        }

        let nodes = numbers.get(HEAD..).ok_or_else(bad)?;

        if nodes.len() != side * side * 6 || !numbers.iter().all(|v| v.is_finite()) || x1 <= x0 || y1 <= y0 {
            return Err(bad());
        }

        let (mut base, mut up) = (Vec::new(), Vec::new());

        for n in nodes.as_chunks::<6>().0 {
            base.push(DVec3::new(n[0], n[1], n[2]));
            up.push(DVec3::new(n[3], n[4], n[5]));
        }

        Ok(Self {
            min: [x0, y0],
            max: [x1, y1],
            side,
            cubic,
            vertical_scale,
            base,
            up,
        })
    }

    /// The CRS positions of the nodes, row after row: what the reader computes `base` and `up` of
    #[must_use]
    pub fn nodes(min: [f64; 2], max: [f64; 2], side: usize) -> Vec<[f64; 2]> {
        let step = |i: usize, a: f64, b: f64| a + (b - a) * i as f64 / (side - 1) as f64;

        (0..side * side)
            .map(|k| [step(k % side, min[0], max[0]), step(k / side, min[1], max[1])])
            .collect()
    }

    /// The ECEF offset from the anchor of a point (CRS units); outside the square, the nearest cell carries on
    #[must_use]
    pub fn point(&self, x: f64, y: f64, z: f64) -> DVec3 {
        let last = (self.side - 1) as f64;
        let u = ((x - self.min[0]) / (self.max[0] - self.min[0]) * last).clamp(-1.0, last + 1.0);
        let v = ((y - self.min[1]) / (self.max[1] - self.min[1]) * last).clamp(-1.0, last + 1.0);

        if self.cubic {
            return self.cubic_point(u, v, z);
        }

        // The cell, kept inside so that its four nodes exist; extrapolated past the edges
        let (i, j) = (u.floor().clamp(0.0, last - 1.0), v.floor().clamp(0.0, last - 1.0));
        let (s, t) = (u - i, v - j);
        let at = |di: usize, dj: usize| (j as usize + dj) * self.side + i as usize + di;
        let mix = |nodes: &[DVec3]| {
            let bottom = nodes[at(0, 0)].lerp(nodes[at(1, 0)], s);
            let top = nodes[at(0, 1)].lerp(nodes[at(1, 1)], s);

            bottom.lerp(top, t)
        };

        mix(&self.base) + mix(&self.up) * (z * self.vertical_scale)
    }

    /// `point` from the 16 nodes about it (`u`, `v` in cells from the first node): the cubics through them
    fn cubic_point(&self, u: f64, v: f64, z: f64) -> DVec3 {
        // The first of the four nodes along an axis, and what each counts for
        let along = |at: f64| {
            let first = (at.floor() - 1.0).clamp(0.0, (self.side - 4) as f64);

            (first as usize, cubic_weights(at - first))
        };
        let ((i, columns), (j, rows)) = (along(u), along(v));
        let height = z * self.vertical_scale;
        let mut out = DVec3::ZERO;

        for (dj, row) in rows.into_iter().enumerate() {
            for (di, column) in columns.into_iter().enumerate() {
                let node = (j + dj) * self.side + i + di;

                out += (self.base[node] + self.up[node] * height) * (row * column);
            }
        }

        out
    }
}

/// What the values at 0, 1, 2 and 3 count for in the cubic through them, at `t` (Lagrange)
fn cubic_weights(t: f64) -> [f64; 4] {
    let (a, b, c) = (t - 1.0, t - 2.0, t - 3.0);

    [-a * b * c / 6.0, t * b * c / 2.0, -t * a * c / 2.0, t * a * b / 6.0]
}

/// Nodes along a side of the grid of a square of `side` metres: one every `CELL` at most, 2 to `MAX_SIDE` (a square
/// past a kilometre has them farther apart, and is interpolated cubically)
#[must_use]
pub fn grid_side(side: f64) -> usize {
    ((side / CELL).ceil() as usize + 1).clamp(2, MAX_SIDE)
}

/// What a CRS gives of its units: the ground of its altitudes, the metres of a unit of z, and of x and y (measured on
/// the projection at the cloud's center); and the metres the page raises the cloud by
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Units {
    /// Altitudes above the geoid (IGN69): raised by the geoid's height there to ellipsoidal heights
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

/// The grid positioning the points of a node's cube (`cube`: its minimum corner and side, CRS units), its anchor (the
/// center of the cube), the vertical there and the altitude of the anchor; `inverse` the CRS's x, y pairs to
/// longitudes, latitudes (degrees), called once for the whole grid
///
/// # Errors
///
/// When `inverse` fails
pub fn node_grid(
    (min, side): ([f64; 3], f64),
    units: &Units,
    inverse: impl Fn(&[f64]) -> Result<Vec<f64>, String>,
) -> Result<(PositionGrid, DVec3, DVec3, f64), String> {
    let metres = side * units.metres;
    let nodes_per_side = grid_side(metres);
    let (lo, hi) = ([min[0], min[1]], [min[0] + side, min[1] + side]);
    let nodes = PositionGrid::nodes(lo, hi, nodes_per_side);
    let mut xy: Vec<f64> = nodes.iter().flatten().copied().collect();

    xy.extend([min[0] + side / 2.0, min[1] + side / 2.0]);

    let lonlat = inverse(&xy)?;
    let (pairs, center) = lonlat.as_chunks::<2>().0.split_at(nodes_per_side * nodes_per_side);
    let [lon, lat] = center[0];
    let base = (min[2] + side / 2.0) * units.vertical;
    let anchor = geodesy::to_ecef(lon, lat, units.ground(lon, lat) + base);
    let up = geodesy::enu(lon, lat)[2];
    let grid = PositionGrid {
        min: lo,
        max: hi,
        side: nodes_per_side,
        cubic: metres / (nodes_per_side - 1) as f64 > LINEAR_CELL,
        vertical_scale: units.vertical,
        base: pairs
            .iter()
            .map(|&[lon, lat]| geodesy::to_ecef(lon, lat, units.ground(lon, lat)) - anchor)
            .collect(),
        up: pairs.iter().map(|&[lon, lat]| geodesy::enu(lon, lat)[2]).collect(),
    };

    Ok((grid, anchor, up, base))
}

/// Where points of the CRS are: the longitude, latitude (degrees) and ellipsoidal height (metres) of each of `points`
/// (x, y, z in CRS units), `inverse` called once for all of them (as `node_grid`'s)
///
/// # Errors
///
/// When `inverse` fails
pub fn geodetic(
    points: &[[f64; 3]],
    units: &Units,
    inverse: impl Fn(&[f64]) -> Result<Vec<f64>, String>,
) -> Result<Vec<DVec3>, String> {
    if points.is_empty() {
        return Ok(Vec::new());
    }

    let xy: Vec<f64> = points.iter().flat_map(|p| [p[0], p[1]]).collect();
    let lonlat = inverse(&xy)?;

    Ok(points
        .iter()
        .zip(lonlat.as_chunks::<2>().0)
        .map(|(point, &[lon, lat])| DVec3::new(lon, lat, units.ground(lon, lat) + point[2] * units.vertical))
        .collect())
}

/// The metres of a unit of a cloud's CRS: the distance between the octree's center and a point a half side east of it
/// (`inverse`: x, y pairs of the CRS to longitudes and latitudes), divided by the half side
///
/// # Errors
///
/// The inverse's, or a CRS that does not place the points (a distance that is not a positive number)
pub fn unit_metres(info: &Info, inverse: impl Fn(&[f64]) -> Result<Vec<f64>, String>) -> Result<f64, String> {
    let [cx, cy, _] = info.center;
    let lonlat = inverse(&[cx, cy, cx + info.halfsize, cy])?;
    let [lon0, lat0, lon1, lat1] = lonlat[..] else {
        return Err("the CRS's inverse gave no positions".into());
    };
    let metres = geodesy::to_ecef(lon0, lat0, 0.0).distance(geodesy::to_ecef(lon1, lat1, 0.0)) / info.halfsize;

    if metres.is_finite() && metres > 0.0 {
        Ok(metres)
    } else {
        Err("the CRS does not place the points".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A grid over a square of plate carrée degrees standing for a projected CRS: lon = x, lat = y
    fn degrees(min: [f64; 2], max: [f64; 2], side: usize, anchor: DVec3) -> PositionGrid {
        let nodes = PositionGrid::nodes(min, max, side);

        PositionGrid {
            min,
            max,
            side,
            cubic: false,
            vertical_scale: 1.0,
            base: nodes
                .iter()
                .map(|&[x, y]| geodesy::to_ecef(x, y, 0.0) - anchor)
                .collect(),
            up: nodes.iter().map(|&[x, y]| geodesy::enu(x, y)[2]).collect(),
        }
    }

    #[test]
    fn interpolated_points_are_exact_to_the_millimetre() {
        // A square of about 1 km around Notre-Dame de Paris, 9 nodes a side
        let anchor = geodesy::to_ecef(2.35, 48.853, 0.0);
        let (min, max) = ([2.343, 48.849], [2.357, 48.858]);
        let grid = degrees(min, max, 9, anchor);

        for (k, z) in [(0, 0.0), (1, 35.0), (2, 120.0), (3, -20.0)] {
            let (x, y) = (2.3431 + 0.0037 * f64::from(k), 48.8491 + 0.0021 * f64::from(k));
            let exact = geodesy::to_ecef(x, y, z) - anchor;
            let error = (grid.point(x, y, z) - exact).length();

            assert!(error < 1e-3, "{error} m at {x}, {y}, {z}");
        }
        // The numbers handed over give back the grid
        assert_eq!(PositionGrid::parse(&grid.numbers()).unwrap(), grid);
    }

    #[test]
    fn points_of_a_large_node_are_exact_to_the_millimetre() {
        use isard_geodesy::crs::{WEB_MERCATOR_WORLD, lon_lat};

        let world = WEB_MERCATOR_WORLD;
        // Web Mercator metres to longitudes and latitudes, as an EPT of the USGS gives them
        let inverse = |x: f64, y: f64| lon_lat(glam::DVec2::new(x / world + 0.5, 0.5 - y / world));
        let units = Units {
            geoid: false,
            vertical: 1.0,
            metres: 0.83,
            offset: 0.0,
        };

        // Los Angeles: a node of 1.5 km, of 50 km, and the root of the USGS's cloud
        for side in [1_500.0, 50_000.0, 206_728.0] {
            let min = [-13_271_559.0, 3_934_093.0, 0.0];
            let (grid, anchor, ..) = node_grid((min, side), &units, |xy| {
                Ok(xy
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .flat_map(|&[x, y]| inverse(x, y).to_array())
                    .collect())
            })
            .unwrap();

            for k in 0..200 {
                let part = |step: f64| (f64::from(k) * step).fract();
                let (x, y) = (min[0] + side * part(0.618_034), min[1] + side * part(0.754_878));
                let z = 3000.0 * part(0.569_84);
                let place = inverse(x, y);
                let error = (anchor + grid.point(x, y, z)).distance(geodesy::to_ecef(place.x, place.y, z));

                assert!(error < 1e-3, "{error} m in a node of {side} m");
            }
            assert_eq!(PositionGrid::parse(&grid.numbers()).unwrap(), grid);
        }
    }

    #[test]
    fn points_past_the_square_carry_on_from_its_edge() {
        let anchor = geodesy::to_ecef(2.35, 48.853, 0.0);
        let grid = degrees([2.343, 48.849], [2.357, 48.858], 3, anchor);
        let (x, y) = (2.3425, 48.8586);
        let error = (grid.point(x, y, 10.0) - (geodesy::to_ecef(x, y, 10.0) - anchor)).length();

        assert!(error < 0.05, "{error}");
    }

    #[test]
    fn malformed_numbers_are_errors() {
        let grid = degrees([0.0, 0.0], [1.0, 1.0], 2, DVec3::ZERO);
        let numbers = grid.numbers();

        assert!(PositionGrid::parse(&numbers[..10]).is_err());

        let mut bad = numbers.clone();

        bad[4] = 1.0;
        assert!(PositionGrid::parse(&bad).is_err());

        let mut bad = numbers.clone();

        bad[4] = 2.5;
        assert!(PositionGrid::parse(&bad).is_err());

        let mut bad = numbers.clone();

        bad[9] = f64::NAN;
        assert!(PositionGrid::parse(&bad).is_err());

        let mut bad = numbers;

        bad[2] = -1.0;
        assert!(PositionGrid::parse(&bad).is_err());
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
}
