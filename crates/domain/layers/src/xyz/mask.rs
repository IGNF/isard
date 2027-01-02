//! A raster layer shown within polygons only, or outside them (`RasterOptions.mask`): what the polygons leave of each
//! tile. A tile they wholly keep is drawn as it arrives, a tile they wholly leave out is never fetched (its slot
//! cleared), a tile their edges cross gets, for each polygon crossing it, triangles the GPU counts in the stencil
//! (even-odd: the polygon's holes left out) and the box it marks kept from that count: the polygons joined, their
//! union kept. Their rings are clipped to the tile, in its clip space.
//!
//! The masks of a `RasterLayer` are set here too (`set_mask`, `set_data_mask`), and the first applied to a tile as it
//! enters its slot (`push_mask`).

use super::host::{AltitudeSource, RasterHost};
use super::layer::RasterLayer;
use glam::DVec2;
use isard_geodesy::crs::mercator;
use isard_graphic_engine::renderer::ground_pages::MaskPages;
use isard_graphic_engine::renderer::pages::Pool;
use isard_graphic_engine::renderer::pages::slots::Job;
use isard_graphic_engine::scene::shapes;
use isard_map::camera::tiles::TileId;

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
    /// Cut by the polygons crossing it
    Cut {
        /// Each polygon's triangles in turn, each followed by the six of its box; in the tile's clip space (y up)
        vertices: Vec<[f32; 2]>,
        /// The vertices of each polygon's triangles
        counts: Vec<u32>,
    },
}

/// A ring of the mask in Mercator
struct Ring {
    points: Vec<DVec2>,
}

/// A polygon of the mask: its rings (the first its outline, the others its holes, counted even-odd) and its box
struct Polygon {
    rings: Vec<Ring>,
    min: DVec2,
    max: DVec2,
}

/// What a polygon leaves of a tile
enum Part {
    /// Nothing of the tile
    Off,
    /// All of it
    Whole,
    /// Its rings clipped to the tile, crossing it
    Crossing(Vec<Vec<DVec2>>),
}

/// The polygons of a raster layer's mask (each one's holes left out, the polygons joined), and which side is kept
pub struct Mask {
    polygons: Vec<Polygon>,
    /// The layer kept outside the polygons rather than within them
    pub outside: bool,
}

impl Mask {
    /// The mask of polygons of longitudes and latitudes (degrees): `coordinates` in pairs, `lengths` the points of each
    /// ring in turn, `rings` the rings of each polygon in turn; rings of fewer than three points left out
    #[must_use]
    pub fn new(coordinates: &[f64], lengths: &[u32], rings: &[u32], outside: bool) -> Self {
        let mut points = coordinates
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&[lon, lat]| mercator(lon, lat));
        let mut all = lengths
            .iter()
            .map(|&n| points.by_ref().take(n as usize).collect::<Vec<_>>());
        let polygons = rings
            .iter()
            .map(|&n| {
                all.by_ref()
                    .take(n as usize)
                    .filter(|points| points.len() >= 3)
                    .map(|points| Ring { points })
                    .collect::<Vec<_>>()
            })
            .filter(|rings| !rings.is_empty())
            .map(|rings| {
                let (min, max) = bounds(rings.iter().flat_map(|ring| ring.points.iter().copied()));

                Polygon { rings, min, max }
            })
            .collect();

        Self { polygons, outside }
    }

    /// What the mask leaves of `tile`
    #[must_use]
    pub fn cover(&self, tile: TileId) -> Cover {
        let (min, max) = tile.bounds();
        let scale = 2.0 / (max.x - min.x);
        let margin = MARGIN / scale;
        let to_clip = |p: DVec2| DVec2::new((p.x - min.x) * scale - 1.0, 1.0 - (p.y - min.y) * scale);
        let mut crossing = Vec::new();

        for polygon in &self.polygons {
            let near = polygon.max.x >= min.x - margin
                && polygon.min.x <= max.x + margin
                && polygon.max.y >= min.y - margin
                && polygon.min.y <= max.y + margin;

            if !near {
                continue;
            }
            match part(polygon, to_clip) {
                Part::Off => {}
                // One polygon holding the tile keeps it all, whatever the others
                Part::Whole => return if self.outside { Cover::Cleared } else { Cover::Kept },
                Part::Crossing(rings) => crossing.push(rings),
            }
        }
        if crossing.is_empty() {
            return if self.outside { Cover::Kept } else { Cover::Cleared };
        }

        let mut vertices = Vec::new();
        let counts = crossing.iter().map(|rings| push_cut(&mut vertices, rings)).collect();

        Cover::Cut { vertices, counts }
    }
}

/// Appends the triangles of a polygon crossing a tile (a fan from each ring's first point, counted even-odd), then
/// the six vertices of its box; the vertices of its triangles
fn push_cut(vertices: &mut Vec<[f32; 2]>, rings: &[Vec<DVec2>]) -> u32 {
    let before = vertices.len();
    let fans = rings.iter().flat_map(|ring| {
        let apex = ring[0];

        ring[1..].windows(2).flat_map(move |edge| [apex, edge[0], edge[1]])
    });

    vertices.extend(fans.map(|p| [p.x as f32, p.y as f32]));

    let count = (vertices.len() - before) as u32;
    // Its box, within the square, as two triangles
    let (lo, hi) = bounds(rings.iter().flatten().copied());
    let [a, b, c, d] = [[lo.x, lo.y], [hi.x, lo.y], [hi.x, hi.y], [lo.x, hi.y]].map(|[x, y]| [x as f32, y as f32]);

    vertices.extend([a, b, c, a, c, d]);

    count
}

/// The box of some points: (min, max), zero for none
fn bounds(points: impl Iterator<Item = DVec2>) -> (DVec2, DVec2) {
    points
        .map(|p| (p, p))
        .reduce(|(min, max), (p, _)| (min.min(p), max.max(p)))
        .unwrap_or_default()
}

/// What a polygon leaves of a tile: its rings clipped to it (`to_clip`: a Mercator point in the tile's clip space)
fn part(polygon: &Polygon, to_clip: impl Fn(DVec2) -> DVec2) -> Part {
    let clipped: Vec<Vec<DVec2>> = polygon
        .rings
        .iter()
        .map(|ring| clip(ring.points.iter().map(|&p| to_clip(p))))
        .filter(|ring| area(ring).abs() > 1e-12)
        .collect();
    // A ring clipped to the whole square holds the tile; any other crosses it
    let whole = |ring: &Vec<DVec2>| area(ring).abs() >= SIDE * SIDE * (1.0 - 1e-9);

    if clipped.iter().any(|ring| !whole(ring)) {
        Part::Crossing(clipped)
    } else if clipped.len() % 2 == 1 {
        Part::Whole
    } else {
        Part::Off
    }
}

/// A ring clipped to the square of side `SIDE` around the tile: what the ring covers of the square
fn clip(ring: impl Iterator<Item = DVec2>) -> Vec<DVec2> {
    let limit = 1.0 + MARGIN;

    isard_graphic_engine::scene::clip::clip_ring(ring.collect(), DVec2::splat(-limit), DVec2::splat(limit))
}

/// The signed area of a ring (shoelace)
fn area(ring: &[DVec2]) -> f64 {
    shapes::area(ring) / 2.0
}

/// A mask of data a raster layer is cut by: another raster layer's tiles, or a vector tile layer's polygons, read
/// where the layer is drawn
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DataMask {
    /// The other layer
    pub by: u32,
    /// Where its tiles keep the layer: by their alpha or their altitudes, within or outside
    pub cut: isard_graphic_engine::renderer::ground_pages::Cut,
}

impl<H: RasterHost, A: AltitudeSource<H>> RasterLayer<H, A> {
    /// Shows the layer within the mask's polygons only, or outside them (None: everywhere); its tiles loaded again,
    /// unless it had no such mask and has none still
    pub fn set_mask(&mut self, mask: Option<Mask>) {
        if self.mask.is_none() && mask.is_none() {
            return;
        }
        self.mask = mask;
        self.abort_requests();
        self.tiles.slot_jobs_mut().clear();
        // What reads the pool looks at it again whole
        self.tiles.forget();
    }

    /// Shows the layer where another layer's tiles keep it (`DataMask`; None: everywhere): cut as it is drawn
    /// into the ground's pages (`isard_graphic_engine::renderer::ground_pages`), its own tiles left as they are
    pub fn set_data_mask(&mut self, mask: Option<DataMask>) {
        self.data_mask = mask;
        self.mask_pages = None;
    }

    /// The mask of data it is cut by
    #[must_use]
    pub fn data_mask(&self) -> Option<DataMask> {
        self.data_mask
    }

    /// Gives it the tiles its mask's layer holds as a frame begins (none: the layer is gone, nothing of this one is
    /// drawn)
    pub fn set_mask_pages(&mut self, pages: Option<MaskPages>) {
        self.mask_pages = pages;
    }

    /// Whether the tiles its mask's layer holds in `pool` changed since it was given them (`set_mask_pages`): its pages
    /// are out of date
    #[must_use]
    pub fn mask_changed(&self, pool: &Pool) -> bool {
        self.mask_pages
            .as_ref()
            .is_none_or(|pages| pages.generation() != pool.generation())
    }

    /// The layer's mask applied to the tile just put into `slot`; left out whole too: an image fetched before the mask
    /// changed
    pub(super) fn push_mask(&mut self, tile: TileId, slot: u16) {
        match self.mask.as_ref().map(|m| (m.cover(tile), m.outside)) {
            Some((Cover::Cut { vertices, counts }, outside)) => self.tiles.slot_jobs_mut().push(Job::Cut {
                slot,
                vertices,
                counts,
                outside,
            }),
            Some((Cover::Cleared, _)) => self.tiles.slot_jobs_mut().push(Job::Clear(slot)),
            Some((Cover::Kept, _)) | None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use isard_geodesy::crs::lon_lat;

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
        let mask = Mask::new(&ring, &[4], &[1], false);

        assert_eq!(mask.cover(tile), Cover::Kept);
        assert_eq!(mask.cover(TileId::new(10, 600, 340)), Cover::Cleared);

        let outside = Mask::new(&ring, &[4], &[1], true);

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

        assert_eq!(Mask::new(&ring, &[4, 4], &[2], false).cover(tile), Cover::Cleared);
    }

    #[test]
    fn a_polygon_across_a_tile_cuts_it_along_its_edge() {
        let tile = TileId::new(10, 512, 340);
        let (min, max) = tile.bounds();
        let side = max - min;
        // The west half of the tile, and far past it on the other sides
        let ring = square(min - side, DVec2::new(min.x + side.x * 0.5, max.y + side.y));
        let Cover::Cut {
            vertices: triangles,
            counts,
        } = Mask::new(&ring, &[4], &[1], false).cover(tile)
        else {
            panic!("the tile is cut");
        };
        let xs: Vec<f32> = triangles.iter().map(|p| p[0]).collect();

        // One polygon: its triangles, then its box
        assert_eq!(counts.len(), 1);
        assert_eq!(counts[0] % 3, 0);
        assert_eq!(triangles.len(), counts[0] as usize + 6);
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
    fn two_polygons_that_overlap_join() {
        let tile = TileId::new(10, 512, 340);
        let (min, max) = tile.bounds();
        let side = max - min;
        // Each holds the tile: as one ring of two, even-odd would leave it out
        let rings = [
            square(min - side, max + side),
            square(min - side * 2.0, max + side * 2.0),
        ]
        .concat();

        assert_eq!(Mask::new(&rings, &[4, 4], &[1, 1], false).cover(tile), Cover::Kept);
        assert_eq!(Mask::new(&rings, &[4, 4], &[1, 1], true).cover(tile), Cover::Cleared);
        // A polygon whose hole holds the tile, and another polygon holding it: kept
        let holed = [
            square(min - side * 2.0, max + side * 2.0),
            square(min - side, max + side),
            square(min - side * 0.5, max + side * 0.5),
        ]
        .concat();

        assert_eq!(Mask::new(&holed, &[4, 4, 4], &[2, 1], false).cover(tile), Cover::Kept);
    }

    #[test]
    fn rings_of_fewer_than_three_points_are_left_out() {
        let mask = Mask::new(&[0.0, 0.0, 1.0, 1.0], &[2], &[1], false);

        assert_eq!(mask.cover(TileId::new(0, 0, 0)), Cover::Cleared);
    }
}
