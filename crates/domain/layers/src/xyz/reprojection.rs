//! A raster in another tile grid (a tile matrix set in Lambert-93, in a polar stereographic projection, in longitudes
//! and latitudes…, or a WMS asked for a box in its CRS) reprojected into the Web Mercator tiles the engine draws: the
//! planning half. For each Mercator tile a mesh of 17 × 17 of its points is projected into the source's CRS (289
//! points a tile whatever its size: the only projection work), the source level whose pixels have the tile's size is
//! picked, and the source tiles the tile spans are listed. The plan says where each point of the mesh falls in the
//! mosaic of those tiles; the drawing reads only the plan and knows no projection.
//!
//! The mesh is a fixed grid of cells, as Cesium's is (which only turns Web Mercator into longitudes and
//! latitudes), not `OpenLayers`' adaptive triangulation: the same
//! cost for every tile, one loop to read, and an interpolation error under the pixel from level 5 on.

use crate::tile_template::grid_tile_url;
use glam::DVec2;
use isard_geodesy::crs::{Crs, WEB_MERCATOR_MAX_LATITUDE, lon_lat, longitude_near, mercator};
use isard_graphic_engine::renderer::pages::slots::CELLS;

/// Points of the mesh along each side of a tile
const POINTS: usize = CELLS + 1;
/// How many levels finer than the pixel size across the source level may be, where the grid stretches one axis
/// (towards the poles in longitudes and latitudes)
const MAX_BOOST: f64 = 8.0;
/// Pixels of a mosaic at most: a coarser level beyond, nothing if even the coarsest is larger
const MAX_MOSAIC: f64 = 2048.0 * 2048.0;
/// The latitude past which Web Mercator's tiles stop and a polar cap begins (degrees)
pub const CAP_LATITUDE: f64 = WEB_MERCATOR_MAX_LATITUDE;

/// The source's CRS as the planning takes it: points converted in place, two numbers each, NaN where it has none.
/// `isard_geodesy`'s CRSs natively; in a browser, the page's geodesy module, which holds the CRSs the application
/// registered or computes itself
pub trait SourceCrs {
    /// Longitudes and latitudes (degrees) to the CRS's coordinates (x east, y north)
    fn forward_points(&mut self, points: &mut [f64]);
    /// The CRS's coordinates to longitudes and latitudes (degrees)
    fn inverse_points(&mut self, points: &mut [f64]);
}

impl SourceCrs for Crs {
    fn forward_points(&mut self, points: &mut [f64]) {
        self.forward_strided(points, 2);
    }

    fn inverse_points(&mut self, points: &mut [f64]) {
        for p in points.as_chunks_mut::<2>().0 {
            *p = self.inverse(DVec2::from_array(*p)).to_array();
        }
    }
}

/// One level of a source's grid: its tiles of `tile_width` × `tile_height` pixels from the top-left `origin`
#[derive(Clone, Debug, PartialEq)]
pub struct Matrix {
    /// What replaces `{z}` in the source's URL (a WMTS's `TILEMATRIX`)
    pub id: String,
    /// The width of a pixel (CRS units)
    pub resolution: f64,
    /// The height of a pixel (CRS units; a GeoTIFF's in longitudes and latitudes differs from its width)
    pub resolution_y: f64,
    /// The top-left corner of tile (0, 0): x east, y north (CRS units)
    pub origin: [f64; 2],
    /// The width of a tile (pixels)
    pub tile_width: f64,
    /// The height of a tile (pixels)
    pub tile_height: f64,
    /// Tiles across (infinite: unbounded)
    pub matrix_width: f64,
    /// Tiles down (infinite: unbounded)
    pub matrix_height: f64,
    /// The tiles the source has, inclusive (first column, first row, last column, last row): none asked outside
    pub limits: Option<[f64; 4]>,
}

/// The numbers a matrix crosses the page's boundary as, its name apart: resolution, its height, origin x and y, tile
/// width and height, matrix width and height (infinite: unbounded), limits (first column, first row, last column, last
/// row; NaN: none)
pub const MATRIX_NUMBERS: usize = 12;

impl Matrix {
    /// Its numbers, in the order of `MATRIX_NUMBERS`
    #[must_use]
    pub fn to_numbers(&self) -> [f64; MATRIX_NUMBERS] {
        let [x, y] = self.origin;
        let [left, top, right, bottom] = self.limits.unwrap_or([f64::NAN; 4]);

        [
            self.resolution,
            self.resolution_y,
            x,
            y,
            self.tile_width,
            self.tile_height,
            self.matrix_width,
            self.matrix_height,
            left,
            top,
            right,
            bottom,
        ]
    }

    /// The matrix `id` of its numbers
    #[must_use]
    pub fn from_numbers(id: String, n: &[f64; MATRIX_NUMBERS]) -> Self {
        Self {
            id,
            resolution: n[0],
            resolution_y: n[1],
            origin: [n[2], n[3]],
            tile_width: n[4],
            tile_height: n[5],
            matrix_width: n[6],
            matrix_height: n[7],
            limits: (!n[8].is_nan()).then(|| [n[8], n[9], n[10], n[11]]),
        }
    }
}

impl From<&super::tile_matrix_set::TileMatrix> for Matrix {
    /// A level of a tile matrix set completed: its pixels square unless it says, its matrix unbounded unless it says
    fn from(m: &super::tile_matrix_set::TileMatrix) -> Self {
        Self {
            id: m.id.clone(),
            resolution: m.resolution,
            resolution_y: m.resolution_y.unwrap_or(m.resolution),
            origin: m.origin,
            tile_width: m.tile_width,
            tile_height: m.tile_height,
            matrix_width: m.matrix_width.unwrap_or(f64::INFINITY),
            matrix_height: m.matrix_height.unwrap_or(f64::INFINITY),
            limits: m.limits,
        }
    }
}

/// A source's grid ready to plan tiles: its levels, its longitudes and latitudes, and their box in its CRS
#[derive(Clone, Debug, PartialEq)]
pub struct Reprojection {
    /// Its levels, the coarsest first; none for a WMS (one image of each tile's box)
    pub matrices: Vec<Matrix>,
    /// Longitudes and latitudes the source covers (west, south, east, north; `eastward`): nothing asked outside
    pub bounds: Option<[f64; 4]>,
    /// The bounds in its CRS (minimum x, minimum y, maximum x, maximum y), a little larger for curved edges
    pub extent: Option<[f64; 4]>,
    /// The middle longitude of an image that goes on past ±180° in its CRS (`of_image`); None for any other source
    middle_past_antimeridian: Option<f64>,
}

/// A source tile in a plan: its URL and where it goes in the mosaic (pixels)
#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    /// Its URL, from the source's template
    pub url: String,
    /// Its matrix: an index of `Reprojection::matrices`, none for a WMS's image
    pub matrix: Option<usize>,
    /// Its column in its matrix (a WMS's image: the Mercator tile's)
    pub col: i64,
    /// Its row in its matrix, from the north (a WMS's image: the Mercator tile's)
    pub row: i64,
    /// The left of the rectangle of the mosaic it covers (pixels)
    pub x: f64,
    /// The top of that rectangle (pixels)
    pub y: f64,
    /// Its width (pixels)
    pub w: f64,
    /// Its height (pixels)
    pub h: f64,
}

/// How to draw an image of `size` pixels a side (a Mercator tile, a polar cap): the mosaic of the source tiles
/// (`width` × `height` pixels) and, for each point of the mesh (`CELLS` + 1 rows from the north, x then y), its place
/// in the mosaic (pixels), NaN where the source's CRS has none
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    /// The image's side (pixels)
    pub size: f64,
    /// The mosaic's width (pixels)
    pub width: f64,
    /// The mosaic's height (pixels)
    pub height: f64,
    /// The source tiles and their places in the mosaic
    pub sources: Vec<Placed>,
    /// The mosaic's x and y of each point of the mesh
    pub mesh: Vec<f32>,
}

/// A box around points, those not finite left out
#[derive(Clone, Copy)]
pub(crate) struct Bounds([f64; 4]);

impl Bounds {
    const EMPTY: Self = Self([f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY]);

    fn add(&mut self, x: f64, y: f64) {
        if x.is_finite() && y.is_finite() {
            let [x0, y0, x1, y1] = &mut self.0;

            (*x0, *y0, *x1, *y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
        }
    }

    /// The box of points (x, y, x, y…); none without any
    pub(crate) fn of(points: &[f64]) -> Option<[f64; 4]> {
        let mut bounds = Self::EMPTY;

        for &[x, y] in points.as_chunks::<2>().0 {
            bounds.add(x, y);
        }

        bounds.get()
    }

    fn get(self) -> Option<[f64; 4]> {
        (self.0[0] <= self.0[2]).then_some(self.0)
    }
}

/// A box of longitudes and latitudes (west, south, east, north) with its east past 180° when it is given smaller than
/// its west: a box across the antimeridian, as RFC 7946 (5.2) and the OGC's extents write it
#[must_use]
pub fn eastward([west, south, east, north]: [f64; 4]) -> [f64; 4] {
    [west, south, if east < west { east + 360.0 } else { east }, north]
}

/// The levels of tiles in longitudes and latitudes, two 256-pixel tiles side by side at level 0, rows from the north
/// (`WorldCRS84Quad`, NASA's Trek), levels `min` to `max`, `{z}` the level
#[must_use]
pub fn equirectangular(min: u8, max: u8) -> Vec<Matrix> {
    (min..=max)
        .map(|level| {
            let n = f64::from(1u32 << level.min(31));
            let resolution = 180.0 / 256.0 / n;

            Matrix {
                id: level.to_string(),
                resolution,
                resolution_y: resolution,
                origin: [-180.0, 90.0],
                tile_width: 256.0,
                tile_height: 256.0,
                matrix_width: 2.0 * n,
                matrix_height: n,
                limits: None,
            }
        })
        .collect()
}

/// Where a pixel of a polar cap's image lies (`u`, `v` from -1 to 1, rows down; `north` or the south pole): an
/// azimuthal view of the pole, its disc reaching `CAP_LATITUDE`, as the engine draws it
#[must_use]
pub fn cap_lon_lat(north: bool, u: f64, v: f64) -> [f64; 2] {
    let colatitude = (90.0 - CAP_LATITUDE) * u.hypot(v);
    let lon = u.atan2(if north { v } else { -v }).to_degrees();

    [lon, if north { 90.0 - colatitude } else { colatitude - 90.0 }]
}

/// The index in a mesh's numbers of point `i`, `j` (column, row from the north)
fn at(i: usize, j: usize) -> usize {
    2 * (j * POINTS + i)
}

/// CRS units per pixel along the mesh's x and y around its middle (NaN where the CRS has nothing there)
fn pixel_size(points: &[f64], size: f64) -> (f64, f64) {
    let c = CELLS / 2;
    let distance = |p: usize, q: usize| (points[q] - points[p]).hypot(points[q + 1] - points[p + 1]);
    let step = 2.0 * size / CELLS as f64;

    (
        distance(at(c - 1, c), at(c + 1, c)) / step,
        distance(at(c, c - 1), at(c, c + 1)) / step,
    )
}

/// The box (CRS) of the points an image samples: the centers of its edge pixels, interpolated in the mesh as the
/// drawing does, and the inner points of the mesh (should the projection bend); within `clip`, none if empty
fn sampled(points: &[f64], size: f64, clip: [f64; 4]) -> Option<[f64; 4]> {
    let mut bounds = Bounds::EMPTY;

    for j in 1..CELLS {
        for i in 1..CELLS {
            bounds.add(points[at(i, j)], points[at(i, j) + 1]);
        }
    }

    let cell = size / CELLS as f64;
    let mut add = |px: f64, py: f64| {
        let (fx, fy) = (px / cell, py / cell);
        let (i, j) = (
            (fx.floor() as usize).min(CELLS - 1),
            (fy.floor() as usize).min(CELLS - 1),
        );
        let (tx, ty) = (fx - i as f64, fy - j as f64);
        let along = |k: usize| {
            let top = points[at(i, j) + k] + (points[at(i + 1, j) + k] - points[at(i, j) + k]) * tx;
            let bottom = points[at(i, j + 1) + k] + (points[at(i + 1, j + 1) + k] - points[at(i, j + 1) + k]) * tx;

            top + (bottom - top) * ty
        };

        bounds.add(along(0), along(1));
    };
    let mut p = 0.5;

    while p < size {
        add(p, 0.5);
        add(p, size - 0.5);
        add(0.5, p);
        add(size - 0.5, p);
        p += 1.0;
    }

    let b = bounds.get()?;
    let out = [
        b[0].max(clip[0]),
        b[1].max(clip[1]),
        b[2].min(clip[2]),
        b[3].min(clip[3]),
    ];

    (out[0] <= out[2] && out[1] <= out[3]).then_some(out)
}

/// The plan of a WMS's image of `size` pixels: one image of the mesh's box `b` (in the source's CRS), a pixel larger
/// on each side; `key` names it in the URL (`{z}`, `{x}`, `{y}`)
fn one_image(template: &str, key: (i64, i64, i64), size: f64, points: &[f64], b: [f64; 4]) -> Plan {
    let (sx, sy) = pixel_size(points, size);
    let m = if sx.is_finite() && sy.is_finite() {
        sx.max(sy)
    } else {
        0.0
    };
    let [x0, y0, x1, y1] = [b[0] - m, b[1] - m, b[2] + m, b[3] + m];
    let mesh = points
        .as_chunks::<2>()
        .0
        .iter()
        .flat_map(|p| {
            [
                ((p[0] - x0) / (x1 - x0) * size) as f32,
                ((y1 - p[1]) / (y1 - y0) * size) as f32,
            ]
        })
        .collect();
    let (z, x, y) = key;
    let url = grid_tile_url(template, &z.to_string(), (x, y), [x0, y0, x1, y1], (size, size));
    let source = Placed {
        url,
        matrix: None,
        col: x,
        row: y,
        x: 0.0,
        y: 0.0,
        w: size,
        h: size,
    };

    Plan {
        size,
        width: size,
        height: size,
        sources: vec![source],
        mesh,
    }
}

/// The box in `crs` of points at `longitudes`, from the latitude `south` to `north`, a little larger (curved edges);
/// None where the CRS has none of them
fn extent_of(
    longitudes: impl Iterator<Item = f64>,
    (south, north): (f64, f64),
    crs: &mut dyn SourceCrs,
) -> Option<[f64; 4]> {
    let mut points: Vec<f64> = longitudes
        .flat_map(|lon| (0..=8).flat_map(move |j| [lon, south + (north - south) * f64::from(j) / 8.0]))
        .collect();

    crs.forward_points(&mut points);

    let b = Bounds::of(&points)?;
    let margin = 0.01 * (b[2] - b[0]).max(b[3] - b[1]);

    Some([b[0] - margin, b[1] - margin, b[2] + margin, b[3] + margin])
}

impl Reprojection {
    /// The grid of `matrices` (in any order) over `bounds` (longitudes and latitudes) in `crs`
    pub fn new(mut matrices: Vec<Matrix>, bounds: Option<[f64; 4]>, crs: &mut dyn SourceCrs) -> Self {
        matrices.sort_by(|a, b| b.resolution.total_cmp(&a.resolution));

        let bounds = bounds.map(eastward);
        // The bounds' outline and inside projected: the box of the CRS around them, a little larger (curved edges)
        let extent = bounds.and_then(|[w, s, e, n]| {
            // Across the antimeridian, both its sides: a CRS in longitudes has nothing past 180°
            let sides: &[f64] = if e > 180.0 { &[180.0, -180.0] } else { &[] };
            let longitudes = (0..=8)
                .map(|i| w + (e - w) * f64::from(i) / 8.0)
                .map(|lon| if lon > 180.0 { lon - 360.0 } else { lon })
                .chain(sides.iter().copied());

            extent_of(longitudes, (s, n), crs)
        });

        Self {
            matrices,
            bounds,
            extent,
            middle_past_antimeridian: None,
        }
    }

    /// The grid of one image, a file's, over `bounds` (the longitudes and latitudes of its box in `crs`). An image
    /// across the antimeridian, or in longitudes from 0° to 360°, goes on past ±180° in its CRS: a tile there is
    /// planned a whole turn away, where the image has it (`beside_image`)
    pub fn of_image(matrices: Vec<Matrix>, bounds: Option<[f64; 4]>, crs: &mut dyn SourceCrs) -> Self {
        let mut grid = Self::new(matrices, bounds, crs);

        if let Some([west, south, east, north]) = bounds
            && (west < -180.0 || east > 180.0)
        {
            let longitudes = (0..=8).map(|i| west + (east - west) * f64::from(i) / 8.0);

            grid.extent = extent_of(longitudes, (south, north), crs);
            grid.middle_past_antimeridian = Some(f64::midpoint(west, east));
        }

        grid
    }

    /// A longitude as the source's CRS takes it: for an image that goes on past ±180°, its copy nearest the image's
    /// middle; for any other source, as it is
    fn beside_image(&self, lon: f64) -> f64 {
        self.middle_past_antimeridian
            .map_or(lon, |middle| longitude_near(lon, middle))
    }

    /// Whether Mercator tile `z/x/y` lies outside the longitudes and latitudes the source covers (never, for a source
    /// that does not say them): nothing is asked of the source for it
    #[must_use]
    pub fn outside_bounds(&self, (z, x, y): (u8, u32, u32)) -> bool {
        let Some([west, south, east, north]) = self.bounds else {
            return false;
        };
        let tiles = f64::from(1u32 << z.min(31));
        let (x, y) = (f64::from(x), f64::from(y));
        let north_west = lon_lat(DVec2::new(x / tiles, y / tiles));
        let south_east = lon_lat(DVec2::new((x + 1.0) / tiles, (y + 1.0) / tiles));

        // The tile, then its copies a turn east and a turn west, for a source that goes on past 180° or -180°
        let beside = [0.0, 360.0, -360.0]
            .iter()
            .all(|turn| south_east.x + turn <= west || north_west.x + turn >= east);

        beside || north_west.y <= south || south_east.y >= north
    }

    /// The level whose size (`size_of`: a pixel's, a tile's) is the nearest to `target` in ratio, the coarsest of two
    /// as near; 0 without levels
    #[must_use]
    pub fn nearest_level(&self, target: f64, size_of: impl Fn(&Matrix) -> f64) -> usize {
        let off = |m: &Matrix| (size_of(m) / target).log2().abs();

        (1..self.matrices.len()).fold(0, |found, level| {
            if off(&self.matrices[level]) < off(&self.matrices[found]) {
                level
            } else {
                found
            }
        })
    }

    /// The plan of Mercator tile `z/x/y` (`size` pixels a side) from a source of URL `template`; none where the
    /// source has nothing
    pub fn plan_tile(
        &self,
        template: &str,
        (z, x, y): (u8, u32, u32),
        size: f64,
        crs: &mut dyn SourceCrs,
    ) -> Option<Plan> {
        if self.outside_bounds((z, x, y)) {
            return None;
        }

        let tiles = f64::from(1u32 << z.min(31));
        let (x, y) = (f64::from(x), f64::from(y));
        let lon_lat_at = |u: f64, v: f64| lon_lat(DVec2::new(u / tiles, v / tiles));

        let key = (i64::from(z), x as i64, y as i64);
        let step = 1.0 / CELLS as f64;
        // The whole tile moves by the same turn, chosen at its middle
        let middle = lon_lat_at(x + 0.5, y).x;
        let turn = self.beside_image(middle) - middle;

        self.plan_mesh(template, key, size, None, crs, |i, j| {
            let at = lon_lat_at(x + i as f64 * step, y + j as f64 * step);

            [at.x + turn, at.y]
        })
    }

    /// Whether the source reaches past `CAP_LATITUDE` towards the `north` or the south pole (it does without bounds)
    #[must_use]
    pub fn reaches_cap(&self, north: bool) -> bool {
        self.bounds
            .is_none_or(|[_, s, _, n]| if north { n > CAP_LATITUDE } else { s < -CAP_LATITUDE })
    }

    /// The plan of a polar cap's image (`north` or the south pole, `size` pixels a side) from a source of URL
    /// `template`; none where the source does not reach past `CAP_LATITUDE`
    pub fn plan_cap(&self, template: &str, north: bool, size: f64, crs: &mut dyn SourceCrs) -> Option<Plan> {
        if !self.reaches_cap(north) {
            return None;
        }

        // The size of its pixels in the source CRS, along a meridian at the disc's edge (at the pole, the middle of
        // the image, the longitudes meet: the pixel size there says nothing)
        let step = 2.0 * (90.0 - CAP_LATITUDE) / size;
        let edge = if north { CAP_LATITUDE } else { -CAP_LATITUDE };
        let mut points = [0.0, edge, 0.0, if north { edge + step } else { edge - step }];

        crs.forward_points(&mut points);

        let pixel = (points[2] - points[0]).hypot(points[3] - points[1]);
        let pixel = (pixel.is_finite() && pixel > 0.0).then_some(pixel);
        let key = (-1, i64::from(!north), 0);

        self.plan_mesh(template, key, size, pixel, crs, |i, j| {
            let at = |k: usize| 2.0 * k as f64 / CELLS as f64 - 1.0;
            let [lon, lat] = cap_lon_lat(north, at(i), at(j));

            [self.beside_image(lon), lat]
        })
    }

    /// The plan of an image of `size` pixels whose mesh point `i`, `j` (0 to `CELLS`) lies at `lon_lat(i, j)`; `key`
    /// names it in a WMS's URL (`{z}`, `{x}`, `{y}`); `pixel`: the size of its pixels in the source's CRS (by default
    /// measured around its middle)
    fn plan_mesh(
        &self,
        template: &str,
        key: (i64, i64, i64),
        size: f64,
        pixel: Option<f64>,
        crs: &mut dyn SourceCrs,
        lon_lat: impl Fn(usize, usize) -> [f64; 2],
    ) -> Option<Plan> {
        // The mesh in the source's CRS
        let mut points = vec![0.0; 2 * POINTS * POINTS];

        for j in 0..POINTS {
            for i in 0..POINTS {
                let [lon, lat] = lon_lat(i, j);

                (points[at(i, j)], points[at(i, j) + 1]) = (lon, lat);
            }
        }
        crs.forward_points(&mut points);

        let outer = Bounds::of(&points)?;
        let b = match self.extent {
            Some(e) => {
                let b = [
                    outer[0].max(e[0]),
                    outer[1].max(e[1]),
                    outer[2].min(e[2]),
                    outer[3].min(e[3]),
                ];

                if b[0] >= b[2] || b[1] >= b[3] {
                    return None;
                }
                b
            }
            None => outer,
        };
        if self.matrices.is_empty() {
            Some(one_image(template, key, size, &points, b))
        } else {
            self.plan_levels(template, size, pixel, &points, b)
        }
    }

    /// The plan of an image from the source's levels: the level of its pixel size (`pixel`, else measured in the
    /// mesh), coarser while the mosaic would be too large; `b` the box of its mesh within the source's extent
    fn plan_levels(&self, template: &str, size: f64, pixel: Option<f64>, points: &[f64], b: [f64; 4]) -> Option<Plan> {
        let (sx, sy) = pixel_size(points, size);
        let measured = sx.is_finite() && sy.is_finite();
        // The level of the same pixel size, along the axis the grid stretches least (up to MAX_BOOST times finer)
        let target = pixel.unwrap_or(if measured {
            sx.min(sy).max(sx.max(sy) / MAX_BOOST)
        } else {
            (b[2] - b[0]) / size
        });
        // Where the pixels of the image are sampled: the centers of its edge pixels and the mesh, within the extent
        let centers = sampled(points, size, b)?;
        let best = self.nearest_level(target, |m| m.resolution);

        for (level, m) in self.matrices.iter().enumerate().take(best + 1).rev() {
            let [ox, oy] = m.origin;
            let (tw, th, res, res_y) = (m.tile_width, m.tile_height, m.resolution, m.resolution_y);
            let [l0, r0, l1, r1] = m.limits.unwrap_or([0.0, 0.0, f64::INFINITY, f64::INFINITY]);
            // The tiles of the source pixels sampled (those of a weight over a thousandth: an image's edge on a source
            // tile's edge does not fetch the next source tile for nothing)
            let c0 = (((centers[0] - ox) / res - 0.5 + 1e-3) / tw).floor().max(0.0).max(l0);
            let c1 = (((centers[2] - ox) / res + 0.5 - 1e-3) / tw)
                .floor()
                .min(m.matrix_width - 1.0)
                .min(l1);
            let t0 = (((oy - centers[3]) / res_y - 0.5 + 1e-3) / th).floor().max(0.0).max(r0);
            let t1 = (((oy - centers[1]) / res_y + 0.5 - 1e-3) / th)
                .floor()
                .min(m.matrix_height - 1.0)
                .min(r1);

            if c0 > c1 || t0 > t1 {
                return None;
            }

            let (width, height) = ((c1 - c0 + 1.0) * tw, (t1 - t0 + 1.0) * th);

            if width * height > MAX_MOSAIC {
                continue;
            }

            let (c0, c1, t0, t1) = (c0 as i64, c1 as i64, t0 as i64, t1 as i64);
            let sources = (t0..=t1)
                .flat_map(|row| (c0..=c1).map(move |col| (col, row)))
                .map(|(col, row)| {
                    let (c, r) = (col as f64, row as f64);
                    let bbox = [
                        ox + c * tw * res,
                        oy - (r + 1.0) * th * res_y,
                        ox + (c + 1.0) * tw * res,
                        oy - r * th * res_y,
                    ];

                    Placed {
                        url: grid_tile_url(template, &m.id, (col, row), bbox, (tw, th)),
                        matrix: Some(level),
                        col,
                        row,
                        x: (col - c0) as f64 * tw,
                        y: (row - t0) as f64 * th,
                        w: tw,
                        h: th,
                    }
                })
                .collect();
            let (left, top) = (c0 as f64 * tw, t0 as f64 * th);
            let mesh = points
                .as_chunks::<2>()
                .0
                .iter()
                .flat_map(|p| [((p[0] - ox) / res - left) as f32, ((oy - p[1]) / res_y - top) as f32])
                .collect();

            return Some(Plan {
                size,
                width,
                height,
                sources,
                mesh,
            });
        }

        None
    }

    /// The map zooms the grid spans: the pixel size of its finest level, and of its coarsest two levels coarser (where
    /// its tiles still fit a mosaic), measured at the middle of its bounds, or of its coarsest level; 0 to 19 for a
    /// grid without levels
    pub fn zooms(&self, crs: &mut dyn SourceCrs) -> (u8, u8) {
        let (Some(coarse), Some(fine)) = (self.matrices.first(), self.matrices.last()) else {
            return (0, 19);
        };
        let [lon, lat] = if let Some([w, s, e, n]) = self.bounds {
            [f64::midpoint(w, e), f64::midpoint(s, n)]
        } else {
            let [l0, r0, l1, r1] =
                coarse
                    .limits
                    .unwrap_or([0.0, 0.0, coarse.matrix_width - 1.0, coarse.matrix_height - 1.0]);
            let across = coarse.resolution * coarse.tile_width;
            let down = coarse.resolution_y * coarse.tile_height;
            let (cx, cy) = ((l0 + l1 + 1.0) / 2.0, (r0 + r1 + 1.0) / 2.0);
            let mut middle = [coarse.origin[0] + cx * across, coarse.origin[1] - cy * down];

            if (cx + cy).is_finite() {
                crs.inverse_points(&mut middle);
                middle
            } else {
                [0.0, 0.0]
            }
        };
        // CRS units per pixel of a 256-pixel tile at zoom 0 there
        let m = mercator(lon, lat);
        let d = 1e-7;
        let mut points = [lon_lat(m).to_array(), lon_lat(DVec2::new(m.x + d, m.y)).to_array()].concat();

        crs.forward_points(&mut points);

        let zero = (points[2] - points[0]).hypot(points[3] - points[1]) / (d * 256.0);

        if zero.is_nan() || zero <= 0.0 {
            return (0, 19);
        }

        let level = |v: f64| v.clamp(0.0, f64::from(u8::MAX)) as u8;

        (
            level((zero / coarse.resolution).log2().floor() - 2.0),
            level((zero / fine.resolution).log2().round()),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_matrix_comes_back_from_its_numbers() {
        let numbers = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0, 11.0, 12.0];
        let matrix = Matrix::from_numbers("3".into(), &numbers);

        assert_eq!((matrix.origin, matrix.tile_height), ([3.0, 4.0], 6.0));
        assert_eq!(matrix.limits, Some([9.0, 10.0, 11.0, 12.0]));
        assert_eq!(matrix.to_numbers(), numbers);

        let unbounded = Matrix { limits: None, ..matrix };

        assert_eq!(Matrix::from_numbers("3".into(), &unbounded.to_numbers()).limits, None);
    }

    #[test]
    fn a_tile_outside_the_bounds_has_no_plan() {
        let mut crs = Crs::from_epsg(2154).expect("Lambert-93 is built in");
        let grid = Reprojection::new(equirectangular(0, 3), Some([-5.5, 41.0, 10.0, 51.5]), &mut crs);

        // New York at level 8
        assert_eq!(grid.plan_tile("{z}/{x}/{y}", (8, 75, 96), 256.0, &mut crs), None);
    }

    #[test]
    fn the_mesh_is_under_a_pixel_from_the_projection_at_level_5() {
        let mut crs = Crs::from_epsg(2154).expect("Lambert-93 is built in");
        let set = super::super::geoplateforme::lambert93_grid("2154_10cm_6_20", 0, 12);
        let grid = Reprojection::new(set.matrices.iter().map(Into::into).collect(), set.bounds, &mut crs);
        let side = CELLS + 1;

        // The tiles over the north and the south of France
        for tile in [(5, 16, 10), (5, 16, 11)] {
            let plan = grid.plan_tile("{z}/{x}/{y}", tile, 256.0, &mut crs).expect("a plan");
            let (source, matrix) = (&plan.sources[0], &grid.matrices[plan.sources[0].matrix.unwrap()]);
            let point = |i: usize| DVec2::new(f64::from(plan.mesh[2 * i]), f64::from(plan.mesh[2 * i + 1]));

            for cell in 0..(side - 1).pow(2) {
                let (column, row) = (cell % (side - 1), cell / (side - 1));
                let corner = row * side + column;
                let middle =
                    (point(corner) + point(corner + 1) + point(corner + side) + point(corner + side + 1)) / 4.0;
                let at = |k: usize, tile: u32| (f64::from(tile) + (k as f64 + 0.5) / CELLS as f64) / 32.0;
                let mut projected = lon_lat(DVec2::new(at(column, tile.1), at(row, tile.2))).to_array();

                crs.forward_points(&mut projected);

                let exact = DVec2::new(
                    (projected[0] - matrix.origin[0]) / matrix.resolution - source.col as f64 * matrix.tile_width,
                    (matrix.origin[1] - projected[1]) / matrix.resolution_y - source.row as f64 * matrix.tile_height,
                ) + DVec2::new(source.x, source.y);

                assert!(
                    middle.distance(exact) < 1.0,
                    "{tile:?} cell {cell}: {middle} for {exact}"
                );
            }
        }
    }

    #[test]
    fn a_grid_tile_url_writes_numbers_as_javascript_does() {
        let url = grid_tile_url(
            "{z}/{x}/{y}?{bbox}&{width}x{height}",
            "L:3",
            (4, 5),
            [-0.0, 1.5, 600_000.0, 0.1 + 0.2],
            (256.0, 512.0),
        );

        assert_eq!(url, "L:3/4/5?0,1.5,600000,0.30000000000000004&256x512");
    }

    #[test]
    fn a_box_across_the_antimeridian_is_covered_on_both_its_sides() {
        let mut crs = Crs::from_epsg(4326).expect("longitudes and latitudes are built in");
        // Fiji: Suva at 178.4° east, Vanua Balavu at 178.9° west
        let grid = Reprojection::new(equirectangular(0, 8), Some([176.8, -21.0, -178.2, -12.4]), &mut crs);
        let mut plan = |lon: f64, lat: f64| {
            let m = mercator(lon, lat) * 128.0;

            grid.plan_tile("{z}/{x}/{y}", (7, m.x as u32, m.y as u32), 256.0, &mut crs)
        };

        assert!(plan(178.4, -18.1).is_some());
        assert!(plan(-178.9, -17.2).is_some());
        assert!(plan(2.35, -18.0).is_none());
        assert!(plan(170.0, -18.0).is_none() && plan(-170.0, -18.0).is_none());
    }

    /// The grid of an image of one level, tiles of 256 pixels, over a box of its CRS (minimum x, minimum y, maximum x,
    /// maximum y), `resolution` a pixel
    fn image([x0, y0, x1, y1]: [f64; 4], resolution: f64, crs: &mut Crs) -> Reprojection {
        let tiles = |length: f64| (length / resolution / 256.0).ceil();
        let matrix = Matrix {
            id: "0".into(),
            resolution,
            resolution_y: resolution,
            origin: [x0, y1],
            tile_width: 256.0,
            tile_height: 256.0,
            matrix_width: tiles(x1 - x0),
            matrix_height: tiles(y1 - y0),
            limits: None,
        };
        let bounds = crate::xyz::cog::lon_lat_bounds([x0, y0, x1, y1], crs);

        Reprojection::of_image(vec![matrix], bounds, crs)
    }

    #[test]
    fn an_image_from_180_west_to_180_east_is_planned_as_any_grid() {
        for mut crs in [Crs::Geographic, Crs::WebMercator] {
            let edge = crs.forward(180.0, 0.0).x;
            let grid = image([-edge, -edge / 2.0, edge, edge / 2.0], edge / 36_000.0, &mut crs);
            let any = Reprojection::new(grid.matrices.clone(), grid.bounds, &mut crs);

            for tile in [(6, 0, 32), (6, 63, 32), (8, 0, 128), (8, 131, 90), (8, 255, 128)] {
                let plan = grid.plan_tile("{z}/{x}/{y}", tile, 256.0, &mut crs);

                assert!(plan.is_some(), "{tile:?}");
                assert_eq!(plan, any.plan_tile("{z}/{x}/{y}", tile, 256.0, &mut crs), "{tile:?}");
            }
        }
    }

    /// The column of the image, in pixels, that the plan of the tile of level 8 at `lon`, on the equator, gives its
    /// western edge; None without a plan. A tile of level 8 is 1.40625° across, its edges multiples of it from -180°
    fn column_at(grid: &Reprojection, lon: f64, crs: &mut Crs) -> Option<f64> {
        let x = ((lon + 180.0) / 1.40625) as u32;
        let plan = grid.plan_tile("{z}/{x}/{y}", (8, x, 128), 256.0, crs)?;

        Some(plan.sources[0].col as f64 * 256.0 + f64::from(plan.mesh[0]))
    }

    /// Whether a column is the one expected, within a hundredth of a pixel
    fn is_column(column: Option<f64>, expected: f64) -> bool {
        column.is_some_and(|column| (column - expected).abs() < 1e-2)
    }

    #[test]
    fn an_image_past_180_degrees_is_shown_on_both_sides_of_the_antimeridian() {
        let mut crs = Crs::Geographic;

        // The same image written east of 180°, and west of -180°
        for (west, east) in [(178.15, 181.85), (-181.85, -178.15)] {
            let grid = image([west, -5.0, east, 5.0], 0.005, &mut crs);

            // The tiles from 178.59375° and from -180°: 0.44375° and 1.85° from the image's western edge
            assert!(is_column(column_at(&grid, 179.0, &mut crs), 0.44375 / 0.005), "{west}");
            assert!(is_column(column_at(&grid, -179.0, &mut crs), 1.85 / 0.005), "{west}");
            assert_eq!(column_at(&grid, -170.0, &mut crs), None);
            assert_eq!(column_at(&grid, 0.0, &mut crs), None);
        }
    }

    #[test]
    fn an_image_in_longitudes_from_0_to_360_covers_the_western_half_too() {
        let mut crs = Crs::Geographic;
        let grid = image([0.0, -90.0, 360.0, 90.0], 0.005, &mut crs);

        // The tiles from 2.8125° and from -90°, which is 270° in the image
        assert!(is_column(column_at(&grid, 3.0, &mut crs), 2.8125 / 0.005));
        assert!(is_column(column_at(&grid, -89.5, &mut crs), 270.0 / 0.005));
    }

    #[test]
    fn a_web_mercator_image_past_the_world_s_edge_is_shown_on_both_its_sides() {
        let mut crs = Crs::WebMercator;
        // Metres a degree of longitude spans: the radius, 6 378 137 m, by π / 180
        let degree = 6_378_137.0 * std::f64::consts::PI / 180.0;
        let grid = image(
            [178.15 * degree, -500_000.0, 181.85 * degree, 500_000.0],
            500.0,
            &mut crs,
        );

        assert!(is_column(column_at(&grid, 179.0, &mut crs), 0.44375 * degree / 500.0));
        assert!(is_column(column_at(&grid, -179.0, &mut crs), 1.85 * degree / 500.0));
    }
}
