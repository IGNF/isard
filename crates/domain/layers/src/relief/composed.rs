//! A relief of several sources: each source's altitudes of a tile laid over those before it, within its bounds and its
//! mask, `replace`d or raised (`add`) or lowered (`subtract`) by its values. Every layer standing on the relief, and
//! `elevationAt`, follow the composed surface. A source stops at its finest level: its finer tiles are cut from its
//! tile of that level (`cut_from_ancestor`).

use glam::DVec2;
use isard_geodesy::crs::mercator;
use isard_map::camera::tiles::TileId;
use isard_map::ground::kept::SIDE;

const PIXELS: usize = SIDE * SIDE;

/// How a source of a composed relief (`TerrainOptions.sources`) lays its altitudes over those before it: `'replace'`
/// them, or `'add'` or `'subtract'` its values (a height, a depth)
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(isard_api, api(union, rename_all = "lowercase"))]
pub enum TerrainMode {
    /// Its altitudes replace them
    Replace,
    /// Its values (a height) raise them
    Add,
    /// Its values (a depth) lower them
    Subtract,
}

/// Where a source applies: a box (west, south, east, north, degrees) and polygons (their rings of longitudes and
/// latitudes, holes after the outer ring), both when both are given
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Extent {
    /// West, south, east, north (degrees)
    pub bounds: Option<[f64; 4]>,
    /// Polygons, each its rings of longitudes and latitudes
    pub mask: Option<Vec<Vec<Vec<DVec2>>>>,
}

/// The pixels of a tile a source applies to
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Coverage {
    /// None of them
    Nowhere,
    /// All of them
    Everywhere,
    /// 1 for those within (their centers), 0 for the others
    Pixels(Vec<u8>),
}

/// The pixels of `tile` within `extent`: their centers within its bounds and its mask (the rings even-odd, as a
/// `GeoJSON` polygon's holes)
#[must_use]
pub fn coverage(extent: &Extent, tile: TileId) -> Coverage {
    let n = f64::from(1u32 << tile.z);
    let side = SIDE as f64;
    let pixel = |lon: f64, lat: f64| {
        let m = mercator(lon, lat);

        DVec2::new(
            (m.x * n - f64::from(tile.x)) * side,
            (m.y * n - f64::from(tile.y)) * side,
        )
    };
    let rings: Vec<Vec<DVec2>> = extent
        .mask
        .iter()
        .flatten()
        .flatten()
        .map(|ring| ring.iter().map(|p| pixel(p.x, p.y)).collect())
        .collect();
    // The box of each in the tile's pixels: north-west and south-east corners
    let bounds = extent.bounds.map(|[w, s, e, north]| (pixel(w, north), pixel(e, s)));
    let mask_box = extent.mask.is_some().then(|| {
        let points = rings.iter().flatten();

        (
            points.clone().fold(DVec2::INFINITY, |a, &p| a.min(p)),
            points.fold(DVec2::NEG_INFINITY, |a, &p| a.max(p)),
        )
    });
    let boxes: Vec<(DVec2, DVec2)> = bounds.into_iter().chain(mask_box).collect();

    if boxes
        .iter()
        .any(|(nw, se)| se.x <= 0.0 || nw.x >= side || se.y <= 0.0 || nw.y >= side)
    {
        return Coverage::Nowhere;
    }
    if extent.mask.is_none()
        && boxes
            .iter()
            .all(|(nw, se)| nw.x <= 0.0 && nw.y <= 0.0 && se.x >= side && se.y >= side)
    {
        return Coverage::Everywhere;
    }

    let (bounds_nw, bounds_se) = bounds.unwrap_or((DVec2::ZERO, DVec2::splat(side)));
    let mut out = vec![0u8; PIXELS];
    let mut crossings = Vec::new();

    for row in 0..SIDE {
        let cy = row as f64 + 0.5;

        if cy < bounds_nw.y || cy > bounds_se.y {
            continue;
        }

        // Where the rings cross the row, west to east: inside between each pair
        crossings.clear();
        if extent.mask.is_some() {
            for ring in &rings {
                for pair in ring.windows(2) {
                    let (a, b) = (pair[0], pair[1]);

                    if (a.y <= cy) != (b.y <= cy) {
                        crossings.push(a.x + (cy - a.y) / (b.y - a.y) * (b.x - a.x));
                    }
                }
            }
            crossings.sort_by(f64::total_cmp);
        } else {
            crossings.extend([f64::NEG_INFINITY, f64::INFINITY]);
        }

        for pair in crossings.as_chunks::<2>().0 {
            let from = (pair[0] - 0.5).ceil().max((bounds_nw.x - 0.5).ceil()).max(0.0);
            let to = (pair[1] - 0.5).floor().min((bounds_se.x - 0.5).floor()).min(side - 1.0);

            if from <= to {
                out[row * SIDE + from as usize..=row * SIDE + to as usize].fill(1);
            }
        }
    }

    Coverage::Pixels(out)
}

/// The part of `ancestor`'s altitudes (tile `ancestor`, coarser than `tile`) over `tile`, interpolated between its
/// pixels; the nearest where one around is missing
#[must_use]
pub fn cut_from_ancestor(ancestor: &[f32], from: TileId, tile: TileId) -> Vec<f32> {
    let levels = tile.z - from.z;
    let scale = 0.5f64.powi(i32::from(levels));
    let side = SIDE as f64;
    let origin = DVec2::new(
        f64::from(tile.x - (from.x << levels)) * side * scale,
        f64::from(tile.y - (from.y << levels)) * side * scale,
    );
    let at = |i: usize, j: usize| f64::from(ancestor[j.min(SIDE - 1) * SIDE + i.min(SIDE - 1)]);
    let mut out = Vec::with_capacity(PIXELS);

    for row in 0..SIDE {
        let v = (origin.y + (row as f64 + 0.5) * scale - 0.5).max(0.0);
        let (j, fy) = (v.floor() as usize, v - v.floor());

        for column in 0..SIDE {
            let u = (origin.x + (column as f64 + 0.5) * scale - 0.5).max(0.0);
            let (i, fx) = (u.floor() as usize, u - u.floor());
            let top = at(i, j) + (at(i + 1, j) - at(i, j)) * fx;
            let bottom = at(i, j + 1) + (at(i + 1, j + 1) - at(i, j + 1)) * fx;
            let blended = top + (bottom - top) * fy;

            out.push(if blended.is_nan() {
                at(u.round() as usize, v.round() as usize)
            } else {
                blended
            } as f32);
        }
    }

    out
}

/// A source's part of a tile: what it covers and its altitudes there (its grid, else its constant height)
pub struct Layer<'a> {
    /// The pixels it applies to
    pub coverage: &'a Coverage,
    /// Its altitudes of the tile, None where it has none
    pub grid: Option<&'a [f32]>,
    /// Its constant height, for a source of one
    pub height: Option<f64>,
    /// How it lays them over those before it
    pub mode: TerrainMode,
}

impl Layer<'_> {
    /// Whether its altitudes replace all those under it: every pixel covered and with an altitude above `below`
    #[must_use]
    pub fn hides_those_under(&self, below: f64) -> bool {
        self.mode == TerrainMode::Replace
            && *self.coverage == Coverage::Everywhere
            && match self.grid {
                Some(grid) => grid.iter().all(|&h| f64::from(h) > below),
                None => self.height.is_some_and(|h| h > below),
            }
    }

    /// Whether it has anything on the tile
    fn has_altitudes(&self) -> bool {
        *self.coverage != Coverage::Nowhere && (self.grid.is_some() || self.height.is_some())
    }
}

/// The altitudes of a tile composed of `layers`, in order: each one's laid over those before it where it has some
/// (above `below`, the body's no-data); NaN where none has an altitude (filled at the upload); None where no layer has
/// any
#[must_use]
pub fn compose(layers: &[Layer], below: f64) -> Option<Vec<f32>> {
    if !layers.iter().any(Layer::has_altitudes) {
        return None;
    }

    let mut out = vec![f32::NAN; PIXELS];

    for layer in layers.iter().filter(|layer| layer.has_altitudes()) {
        let sign = if layer.mode == TerrainMode::Subtract { -1.0 } else { 1.0 };

        for (i, h) in out.iter_mut().enumerate() {
            let value = layer
                .grid
                .map_or_else(|| layer.height.unwrap_or(f64::NAN), |grid| f64::from(grid[i]));
            let covered = match layer.coverage {
                Coverage::Pixels(pixels) => pixels[i] != 0,
                Coverage::Everywhere | Coverage::Nowhere => true,
            };

            // NaN fails the test too: no altitude there
            if !covered || value.partial_cmp(&below) != Some(std::cmp::Ordering::Greater) {
                continue;
            }
            *h = match layer.mode {
                TerrainMode::Replace => value as f32,
                TerrainMode::Add | TerrainMode::Subtract => (f64::from(*h) + sign * value) as f32,
            };
        }
    }

    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tile_cut_from_its_parent_is_its_quarter_stretched() {
        // The parent's altitude its column: the north-west child spans columns 0 to 128
        let parent: Vec<f32> = (0..PIXELS).map(|i| (i % SIDE) as f32).collect();
        let child = cut_from_ancestor(&parent, TileId { z: 4, x: 3, y: 5 }, TileId { z: 5, x: 6, y: 10 });

        assert_eq!(child[0], 0.0);
        assert!((child[SIDE - 1] - 127.25).abs() < 1e-4);
    }

    #[test]
    fn a_layer_replacing_everything_hides_those_under() {
        let grid = vec![10.0; PIXELS];
        let layer = |coverage, grid| Layer {
            coverage,
            grid,
            height: None,
            mode: TerrainMode::Replace,
        };

        assert!(layer(&Coverage::Everywhere, Some(&grid)).hides_those_under(0.0));
        assert!(!layer(&Coverage::Everywhere, Some(&grid)).hides_those_under(10.0));
        assert!(!layer(&Coverage::Pixels(vec![1; PIXELS]), Some(&grid)).hides_those_under(0.0));
    }
}
