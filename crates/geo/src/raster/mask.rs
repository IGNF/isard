//! A raster layer shown within polygons only, or outside them (`RasterOptions.mask`): what the polygons leave of each
//! tile. A tile they wholly keep is drawn as it arrives, a tile they wholly leave out is never fetched (its slot
//! cleared), a tile their edges cross gets triangles the GPU counts in the stencil (even-odd, as the holes of `GeoJSON`) to
//! clear its texels left out: its rings clipped to the tile, in its clip space.

use crate::view::camera::mercator;
use crate::view::tiles::TileId;
use glam::DVec2;

/// How far past the tile the rings are clipped (clip space, whose tile spans -1 to 1): the edges along the cut stay
/// outside the texels
const MARGIN: f64 = 0.01;
/// The side of the square the rings are clipped to (clip space)
const SIDE: f64 = 2.0 + 2.0 * MARGIN;

/// What the mask leaves of a tile
#[derive(Debug, PartialEq)]
pub enum Cover {
    /// All of it: drawn as it arrives
    Kept,
    /// Nothing: not fetched, its slot cleared
    Cleared,
    /// Its texels cleared where the stencil counts these triangles an even number of times (`Mask::outside`: odd),
    /// their vertices in the tile's clip space (y up)
    Cut(Vec<[f32; 2]>),
}

/// A ring of the mask in Mercator, and its box
struct Ring {
    points: Vec<DVec2>,
    min: DVec2,
    max: DVec2,
}

/// The polygons of a raster layer's mask (rings even-odd: holes, islands within them), and which side is kept
pub struct Mask {
    rings: Vec<Ring>,
    /// The layer kept outside the polygons rather than within them
    pub outside: bool,
}

impl Mask {
    /// The mask of rings of longitudes and latitudes (degrees): `coordinates` in pairs, `lengths` the points of each
    /// ring in turn; rings of fewer than three points left out
    #[must_use]
    pub fn new(coordinates: &[f64], lengths: &[u32], outside: bool) -> Self {
        let mut points = coordinates
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&[lon, lat]| mercator(lon, lat));
        let rings = lengths
            .iter()
            .map(|&n| points.by_ref().take(n as usize).collect::<Vec<_>>())
            .filter(|points| points.len() >= 3)
            .map(|points| {
                let min = points.iter().copied().reduce(DVec2::min).unwrap_or_default();
                let max = points.iter().copied().reduce(DVec2::max).unwrap_or_default();

                Ring { points, min, max }
            })
            .collect();

        Self { rings, outside }
    }

    /// What the mask leaves of `tile`
    #[must_use]
    pub fn cover(&self, tile: TileId) -> Cover {
        let (min, max) = tile.bounds();
        let scale = 2.0 / (max.x - min.x);
        let margin = MARGIN / scale;
        // The rings that reach the tile, in its clip space, clipped to it
        let clipped: Vec<Vec<DVec2>> = self
            .rings
            .iter()
            .filter(|r| r.max.x >= min.x - margin && r.min.x <= max.x + margin)
            .filter(|r| r.max.y >= min.y - margin && r.min.y <= max.y + margin)
            .map(|r| {
                let local = r
                    .points
                    .iter()
                    .map(|&p| DVec2::new((p.x - min.x) * scale - 1.0, 1.0 - (p.y - min.y) * scale));

                clip(local)
            })
            .filter(|ring| area(ring).abs() > 1e-12)
            .collect();
        // A ring clipped to the whole square holds the tile; any other crosses it
        let whole = |ring: &Vec<DVec2>| area(ring).abs() >= SIDE * SIDE * (1.0 - 1e-9);
        let crossing = clipped.iter().any(|ring| !whole(ring));

        if !crossing {
            let within = clipped.len() % 2 == 1;

            return if within == self.outside {
                Cover::Cleared
            } else {
                Cover::Kept
            };
        }

        let triangles = clipped
            .iter()
            .flat_map(|ring| {
                let apex = ring[0];

                ring[1..].windows(2).flat_map(move |edge| [apex, edge[0], edge[1]])
            })
            .map(|p| [p.x as f32, p.y as f32])
            .collect();

        Cover::Cut(triangles)
    }
}

/// A ring clipped to the square of side `SIDE` around the tile (Sutherland-Hodgman, one side after another): what
/// the ring covers of the square, even where it is not convex (edges along the sides then cancel out)
fn clip(ring: impl Iterator<Item = DVec2>) -> Vec<DVec2> {
    let limit = 1.0 + MARGIN;

    [(0, -limit), (0, limit), (1, -limit), (1, limit)]
        .into_iter()
        .fold(ring.collect(), |points, (axis, at)| clip_side(&points, axis, at))
}

/// A ring clipped to one side of the square: the line where coordinate `axis` is `at`, the square on the side of 0
fn clip_side(points: &[DVec2], axis: usize, at: f64) -> Vec<DVec2> {
    let inside = |p: DVec2| if at < 0.0 { p[axis] >= at } else { p[axis] <= at };
    let crossing = |a: DVec2, b: DVec2| a + (b - a) * ((at - a[axis]) / (b[axis] - a[axis]));
    let Some(&last) = points.last() else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(points.len() + 4);
    let mut previous = last;

    for &p in points {
        match (inside(previous), inside(p)) {
            (true, true) => out.push(p),
            (true, false) => out.push(crossing(previous, p)),
            (false, true) => out.extend([crossing(previous, p), p]),
            (false, false) => {}
        }
        previous = p;
    }

    out
}

/// The signed area of a ring (shoelace)
fn area(ring: &[DVec2]) -> f64 {
    let Some(&last) = ring.last() else {
        return 0.0;
    };

    ring.iter()
        .scan(last, |previous, &p| {
            let twice = previous.perp_dot(p);

            *previous = p;
            Some(twice)
        })
        .sum::<f64>()
        / 2.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::camera::lon_lat;

    /// A square ring of longitudes and latitudes around a Mercator box
    fn square(min: DVec2, max: DVec2) -> Vec<f64> {
        [min, DVec2::new(max.x, min.y), max, DVec2::new(min.x, max.y)]
            .iter()
            .flat_map(|&m| {
                let p = lon_lat(m);

                [p.x, p.y]
            })
            .collect()
    }

    #[test]
    fn a_tile_within_the_polygon_is_kept_and_one_outside_cleared() {
        let tile = TileId::new(10, 512, 340);
        let (min, max) = tile.bounds();
        let side = max - min;
        let ring = square(min - side, max + side);
        let mask = Mask::new(&ring, &[4], false);

        assert_eq!(mask.cover(tile), Cover::Kept);
        assert_eq!(mask.cover(TileId::new(10, 600, 340)), Cover::Cleared);

        let outside = Mask::new(&ring, &[4], true);

        assert_eq!(outside.cover(tile), Cover::Cleared);
        assert_eq!(outside.cover(TileId::new(10, 600, 340)), Cover::Kept);
    }

    #[test]
    fn a_hole_over_a_tile_clears_it() {
        let tile = TileId::new(10, 512, 340);
        let (min, max) = tile.bounds();
        let side = max - min;
        let ring = [
            square(min - side, max + side),
            square(min - side * 0.5, max + side * 0.5),
        ]
        .concat();

        assert_eq!(Mask::new(&ring, &[4, 4], false).cover(tile), Cover::Cleared);
    }

    #[test]
    fn a_polygon_across_a_tile_cuts_it_along_its_edge() {
        let tile = TileId::new(10, 512, 340);
        let (min, max) = tile.bounds();
        let side = max - min;
        // The west half of the tile, and far past it on the other sides
        let ring = square(min - side, DVec2::new(min.x + side.x * 0.5, max.y + side.y));
        let Cover::Cut(triangles) = Mask::new(&ring, &[4], false).cover(tile) else {
            panic!("the tile is cut");
        };
        let xs: Vec<f32> = triangles.iter().map(|p| p[0]).collect();

        assert_eq!(triangles.len() % 3, 0);
        // Its east edge through the middle of the tile, x 0 in its clip space; nothing past the margin
        assert!(xs.iter().any(|x| x.abs() < 1e-4));
        assert!(
            triangles
                .iter()
                .flatten()
                .all(|v| v.abs() <= 1.0 + MARGIN as f32 + 1e-5)
        );
    }

    #[test]
    fn rings_of_fewer_than_three_points_are_left_out() {
        let mask = Mask::new(&[0.0, 0.0, 1.0, 1.0], &[2], false);

        assert_eq!(mask.cover(TileId::new(0, 0, 0)), Cover::Cleared);
    }
}
