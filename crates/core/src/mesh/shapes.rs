//! Polygons as triangles, for the fill layers: each polygon is triangulated (earcut, holes included), then cut along
//! a grid of fixed Mercator squares so that no triangle spans more than a square: on the globe the pieces follow the
//! sphere, and neighbours cut along the same grid lines share their vertices (no cracks).
//!
//! Over the relief a fill is drawn as a shadow volume: the polygon lifted into a prism from below the lowest ground to
//! above the highest, its faces counted in the stencil where they lie behind the ground (z-fail), the ground inside
//! the prism then colored. So `Mesh` holds the prism: the triangles twice (the top and the bottom caps) and the
//! walls along the rings, every face turned outwards, which the counting needs (an overlap of two polygons still
//! counts as inside). On flat ground only the top cap is drawn, and only it is built (`triangulate_with`).
//!
//! The vertices are shared: the caps index the points of the rings (earcut's indices), a triangle cut by the grid adds
//! the points of its pieces, the bottom cap is the top one's vertices at level 0, the walls stand on those of the
//! rings and add their crossings of the grid lines. A polygon of n points costs about 2n vertices in relief.
//!
//! Positions are split into a high and a low f32 part (`hi + lo` = the f64 Mercator coordinate): a polygon as large as
//! the world (a veil with a hole) keeps its edges to the centimetre at any zoom, the GPU subtracting the camera center
//! part by part.
//!
//! Submodules: `triangulation` (the fill meshes: earcut, the cut along the grid, the prism, the chunks by square) and
//! `pick` (the polygons as the picking tests them, the prisms' range). Buildings extruded from the same polygons:
//! `city::extrusion`.

mod pick;
pub mod prisms;
mod triangulation;

pub use pick::{Pick, contains, picks_of, prism_range};
pub use triangulation::{
    Chunks, Mesh, Vertex, chunk, levels_by_square, square_for, triangulate, triangulate_in, triangulate_with,
};

use glam::DVec2;

/// Side of the grid squares, Mercator (about 300 km at the equator): on the globe a chord that long sags less than
/// 2 km under the sphere
pub const SQUARE: f64 = 1.0 / 128.0;

/// Polygons in Mercator: polygon `p` has rings `polygon_start[p] .. polygon_start[p + 1]` (the first is the outer one,
/// the others holes), ring `r` the points `points[ring_start[r] .. ring_start[r + 1]]` (closing point optional)
pub struct Polygons<'a> {
    /// Points of every ring, one after the other, Mercator 0-1
    pub points: &'a [DVec2],
    /// Where each ring starts in `points`, with one more entry for the end of the last
    pub ring_start: &'a [u32],
    /// Where each polygon starts in the rings, with one more entry for the end of the last
    pub polygon_start: &'a [u32],
}

/// Polygons kept by a layer (a copy of `Polygons`), to build their mesh again and test points against them
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OwnedPolygons {
    /// As `Polygons::points`
    pub points: Vec<DVec2>,
    /// As `Polygons::ring_start`
    pub ring_start: Vec<u32>,
    /// As `Polygons::polygon_start`
    pub polygon_start: Vec<u32>,
}

impl OwnedPolygons {
    /// A copy of borrowed polygons, offsets kept as they are (checked when read)
    #[must_use]
    pub fn new(polygons: &Polygons) -> Self {
        Self {
            points: polygons.points.to_vec(),
            ring_start: polygons.ring_start.to_vec(),
            polygon_start: polygons.polygon_start.to_vec(),
        }
    }

    /// The polygons borrowed, to triangulate or extrude them
    #[must_use]
    pub fn as_polygons(&self) -> Polygons<'_> {
        Polygons {
            points: &self.points,
            ring_start: &self.ring_start,
            polygon_start: &self.polygon_start,
        }
    }
}

impl Polygons<'_> {
    /// The rings `first..last` (`polygon_rings`) as `triangulate` takes them: without their closing point, empty if
    /// their bounds are off or a point is not a number. A ring starting before the end of the previous ones starts at
    /// that end: offsets running backwards (the same ring read again and again) cost no more than the points there
    /// are, never rings × points (earcut over a pile of identical holes is quadratic)
    pub fn rings(&self, rings: std::ops::Range<usize>) -> impl Iterator<Item = &[DVec2]> {
        let mut end = 0;

        rings.map(move |index| ring(self, index, &mut end))
    }
}

/// The rings of each polygon (`first..last`), clipped to the rings there are and so that two polygons never share a
/// ring: a polygon starting before the end of the previous one starts at that end. Malformed offsets (every polygon
/// claiming every ring) cost no more than the rings there are, never rings × polygons
pub fn polygon_rings(polygons: &Polygons) -> impl Iterator<Item = std::ops::Range<usize>> {
    let rings = polygons.ring_start.len().saturating_sub(1);
    let starts = polygons.polygon_start;
    let mut end = 0;

    (0..starts.len().saturating_sub(1)).map(move |p| {
        let first = (starts[p] as usize).min(rings).max(end);
        let last = (starts[p + 1] as usize).min(rings).max(first);

        end = last;

        first..last
    })
}

/// Points of a ring without its closing point, from `end` on (the end of the previous rings, moved to this one's);
/// empty if its bounds are off or a point is not finite
fn ring<'a>(polygons: &Polygons<'a>, index: usize, end: &mut usize) -> &'a [DVec2] {
    let (Some(&start), Some(&stop)) = (polygons.ring_start.get(index), polygons.ring_start.get(index + 1)) else {
        return &[];
    };
    let stop = (stop as usize).min(polygons.points.len());
    let start = (start as usize).max(*end).min(stop);
    let points = &polygons.points[start..stop];

    *end = (*end).max(stop);

    if !points.iter().all(|p| p.is_finite()) {
        return &[];
    }

    match points {
        [first, .., last] if first == last => &points[..points.len() - 1],
        _ => points,
    }
}

/// Twice the signed area (positive: counterclockwise with x and y as drawn on paper, y up; clockwise on screen, y down)
#[must_use]
pub fn area(points: &[DVec2]) -> f64 {
    let n = points.len();

    (0..n).map(|i| points[i].perp_dot(points[(i + 1) % n])).sum()
}

/// A ring clipped to the box from `min` to `max` (Sutherland–Hodgman, one side after another), unclosed: what the
/// ring covers of the box, even where it is not convex (edges along the sides then cancel out); empty when nothing of
/// it is inside. A crossing lands exactly on its side, whatever the rounding. The one clip of rings to a square: a
/// raster's mask (`raster::mask`), a vector tile's polygons (`cartography::vector_tiles::cut`)
#[must_use]
pub fn clip_to_box(ring: impl Iterator<Item = DVec2>, min: DVec2, max: DVec2) -> Vec<DVec2> {
    [(0, min[0], -1.0), (0, max[0], 1.0), (1, min[1], -1.0), (1, max[1], 1.0)]
        .into_iter()
        .fold(ring.collect(), |points, (axis, at, side)| {
            clip_side(&points, axis, at, side)
        })
}

/// A ring clipped to one side of a box: the line where coordinate `axis` is `at`, the box on the side `side` points
/// away from (1: below it, -1: above it). The side tested by a sign and the crossing built on the line: the clip a
/// raster's mask runs on every tile it crosses stays as fast as it was
fn clip_side(points: &[DVec2], axis: usize, at: f64, side: f64) -> Vec<DVec2> {
    let other = 1 - axis;
    let inside = |p: DVec2| (at - p[axis]) * side >= 0.0;
    let crossing = |a: DVec2, b: DVec2| {
        let t = (at - a[axis]) / (b[axis] - a[axis]);
        let mut p = DVec2::splat(at);

        p[other] = a[other] + (b[other] - a[other]) * t;
        p
    };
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

/// Tests of the shapes: the fill meshes (caps, prism, cut along the grid, chunks).
#[cfg(test)]
mod tests {
    use super::triangulation::{CHUNKS_ACROSS, crossings, squares};
    use super::*;
    use glam::DVec3;

    /// Points of the prism in 3D (z = level), and its triangles
    fn faces(mesh: &Mesh, range: std::ops::Range<usize>) -> Vec<[DVec3; 3]> {
        mesh.indices[range]
            .as_chunks::<3>()
            .0
            .iter()
            .map(|t| {
                [t[0], t[1], t[2]].map(|i| {
                    let v = mesh.vertices[i as usize];

                    v.position().extend(f64::from(v.level) * 1e-3)
                })
            })
            .collect()
    }

    fn square_with_hole(size: f64) -> (Vec<DVec2>, Vec<u32>, Vec<u32>) {
        let o = DVec2::new(0.5, 0.33);
        let s = size;
        let points = vec![
            o,
            o + DVec2::new(s, 0.0),
            o + DVec2::new(s, s),
            o + DVec2::new(0.0, s),
            o,
            // The hole, the same way round (any way works)
            o + DVec2::new(s * 0.25, s * 0.25),
            o + DVec2::new(s * 0.75, s * 0.25),
            o + DVec2::new(s * 0.75, s * 0.75),
            o + DVec2::new(s * 0.25, s * 0.75),
        ];

        (points, vec![0, 5, 9], vec![0, 2])
    }

    fn mesh(size: f64) -> Mesh {
        let (points, ring_start, polygon_start) = square_with_hole(size);

        triangulate(&Polygons {
            points: &points,
            ring_start: &ring_start,
            polygon_start: &polygon_start,
        })
    }

    fn total_area(mesh: &Mesh) -> f64 {
        faces(mesh, 0..mesh.top)
            .iter()
            .map(|[a, b, c]| (b.truncate() - a.truncate()).perp_dot(c.truncate() - a.truncate()) / 2.0)
            .sum()
    }

    #[test]
    fn the_top_cap_covers_the_polygon_without_its_hole() {
        let s = 1e-3;
        let m = mesh(s);

        assert!(
            (total_area(&m) - s * s * 0.75).abs() < s * s * 1e-9,
            "{}",
            total_area(&m)
        );
        // Every top triangle faces up
        assert!(
            faces(&m, 0..m.top)
                .iter()
                .all(|[a, b, c]| (*b - *a).cross(*c - *a).z > 0.0)
        );
    }

    #[test]
    fn large_polygons_are_cut_along_the_grid() {
        // 10 squares across: no piece wider than a square, the area kept
        let s = SQUARE * 10.0;
        let m = mesh(s);

        assert!((total_area(&m) - s * s * 0.75).abs() < s * s * 1e-9);

        for [a, b, c] in faces(&m, 0..m.top) {
            let (lo, hi) = (a.min(b).min(c), a.max(b).max(c));

            assert!(hi.x - lo.x <= SQUARE * (1.0 + 1e-9) && hi.y - lo.y <= SQUARE * (1.0 + 1e-9));
        }
    }

    #[test]
    fn the_prism_is_closed_and_turned_outwards() {
        let m = mesh(1e-3);
        let all = faces(&m, 0..m.indices.len());
        // Closed: the area vectors of its faces add up to nothing
        let sum: DVec3 = all.iter().map(|[a, b, c]| (*b - *a).cross(*c - *a)).sum();
        let scale: f64 = all.iter().map(|[a, b, c]| (*b - *a).cross(*c - *a).length()).sum();

        assert!(sum.length() < scale * 1e-9, "{sum:?}");

        // Outwards: each wall faces away from the middle of the ring it borders (the outer ring's walls away from the
        // center, the hole's towards it)
        let center = DVec2::new(0.5 + 5e-4, 0.33 + 5e-4);

        for [a, b, c] in faces(&m, m.walls..m.indices.len()) {
            let n = (b - a).cross(c - a).truncate();
            let middle = ((a + b + c) / 3.0).truncate();
            let outer = (middle - center).abs().max_element() > 3e-4;
            let away = n.dot(middle - center) > 0.0;

            assert_eq!(away, outer, "wall at {middle:?}");
        }
    }

    #[test]
    fn small_layers_are_cut_finer_on_the_same_grid() {
        assert_eq!(square_for(DVec2::ZERO, DVec2::ONE), SQUARE);

        let s = square_for(DVec2::new(0.5, 0.3), DVec2::new(0.505, 0.302));

        assert!(
            s < SQUARE && 0.005 / s >= CHUNKS_ACROSS && 0.005 / s < 2.0 * CHUNKS_ACROSS,
            "{s}"
        );
        // A power of two of the squares: their grid lines are lines of the coarse grid
        assert_eq!((SQUARE / s).fract(), 0.0);
        assert!((SQUARE / s).log2().fract().abs() < 1e-12);
        assert_eq!(square_for(DVec2::ONE, DVec2::ONE), SQUARE);
    }

    #[test]
    fn chunks_sort_triangles_by_square_keeping_their_order() {
        let size = 2e-3;
        let (points, ring_start, polygon_start) = square_with_hole(size);
        let polygons = Polygons {
            points: &points,
            ring_start: &ring_start,
            polygon_start: &polygon_start,
        };
        let square = square_for(points[0], points[2]);
        let mut m = triangulate_in(&polygons, square);
        let before = m.indices.clone();
        let place: std::collections::HashMap<[u32; 3], usize> = before
            .as_chunks::<3>()
            .0
            .iter()
            .enumerate()
            .map(|(k, t)| (*t, k))
            .collect();
        let area = total_area(&m);
        let c = chunk(&mut m, square);

        assert_eq!(c.top.len(), c.grid.len() + 1);
        assert_eq!(*c.top.last().unwrap() as usize, m.top);
        assert_eq!(*c.rest.last().unwrap() as usize, m.indices.len());
        assert!(c.grid.len() > 100, "{}", c.grid.len());

        // The same triangles, each in its square
        let mut sorted = before.as_chunks::<3>().0.to_vec();
        let mut after = m.indices.as_chunks::<3>().0.to_vec();

        sorted.sort_unstable();
        after.sort_unstable();
        assert_eq!(sorted, after);
        assert!((total_area(&m) - area).abs() < area * 1e-12);

        for s in 0..c.grid.len() {
            for t in m.indices[c.top[s] as usize..c.top[s + 1] as usize].as_chunks::<3>().0 {
                let p = t.iter().map(|&i| m.vertices[i as usize].position()).sum::<DVec2>() / 3.0;

                assert_eq!(c.grid.square(p) as usize, s);
            }

            // Order kept within a square
            let order: Vec<usize> = m.indices[c.top[s] as usize..c.top[s + 1] as usize]
                .as_chunks::<3>()
                .0
                .iter()
                .map(|t| place[t])
                .collect();

            assert!(order.is_sorted());
        }
    }

    #[test]
    fn caps_and_walls_share_their_vertices() {
        let m = mesh(1e-3);

        // 8 points: the top cap indexes them, the bottom cap their copies at level 0, the walls stand on both
        assert_eq!((m.top_vertices, m.vertices.len()), (8, 16));
        assert_eq!((m.top, m.walls, m.indices.len()), (8 * 3, 16 * 3, 16 * 3 + 8 * 6));
        assert!(m.vertices[..8].iter().all(|v| v.level > 0.5));
        assert!(m.vertices[8..].iter().all(|v| v.level < 0.5));
        assert!(m.indices[..m.top].iter().all(|&i| i < 8));

        // Cut by the grid: the walls add their crossings, two vertices each, the pieces their points
        let big = mesh(SQUARE * 3.0);
        let n = big.vertices.len() as u32;

        assert!(big.indices.iter().all(|&i| i < n));
        assert!(big.indices[..big.top].iter().all(|&i| (i as usize) < big.top_vertices));
        assert!(
            big.vertices.len() * 3 < big.indices.len() * 2,
            "{} {}",
            big.vertices.len(),
            big.indices.len()
        );
    }

    #[test]
    fn flat_meshes_are_the_top_cap_of_the_prism() {
        let (points, ring_start, polygon_start) = square_with_hole(SQUARE * 3.0);
        let polygons = Polygons {
            points: &points,
            ring_start: &ring_start,
            polygon_start: &polygon_start,
        };
        let prism = triangulate_with(&polygons, SQUARE, true);
        let flat = triangulate_with(&polygons, SQUARE, false);

        assert_eq!(
            (flat.top, flat.walls, flat.indices.len()),
            (prism.top, prism.top, prism.top)
        );
        assert_eq!(flat.vertices.len(), prism.top_vertices);
        assert_eq!(flat.vertices, prism.vertices[..prism.top_vertices]);
        assert_eq!(flat.indices, prism.indices[..prism.top]);
        assert_eq!((flat.min, flat.max), (prism.min, prism.max));
    }

    #[test]
    fn polygons_starting_inside_the_previous_one_share_no_ring() {
        let (mut points, mut ring_start, mut polygon_start) = square_with_hole(SQUARE * 1.5);
        let o = DVec2::new(0.6, 0.4);

        points.extend([o, o + DVec2::X * 1e-3, o + DVec2::ONE * 1e-3, o]);
        ring_start.push(points.len() as u32);
        // Polygon 1 starts at ring 1 (inside polygon 0), polygon 2 at ring 3, past the rings
        polygon_start.extend([1, 3, 4]);

        let polygons = Polygons {
            points: &points,
            ring_start: &ring_start,
            polygon_start: &polygon_start,
        };
        let rings: Vec<_> = polygon_rings(&polygons).collect();

        assert_eq!(rings, [0..2, 2..2, 2..3, 3..3]);
        assert_eq!(
            polygons.rings(rings[2].clone()).map(<[DVec2]>::len).collect::<Vec<_>>(),
            [3]
        );

        let kept = OwnedPolygons::new(&polygons);
        let (a, b) = (triangulate(&polygons), triangulate(&kept.as_polygons()));

        assert_eq!((a.vertices, a.indices), (b.vertices, b.indices));
    }

    #[test]
    fn overlapping_polygons_cost_only_the_rings_there_are() {
        // 10,000 polygons each claiming all 10,000 rings: each ring goes to one polygon only
        let points = [DVec2::ZERO, DVec2::X * 1e-6, DVec2::ONE * 1e-6];
        let ring_start: Vec<u32> = (0..=10_000).map(|_| 0).chain([3]).collect();
        let polygon_start: Vec<u32> = (0..=10_000).map(|p| if p % 2 == 0 { 0 } else { u32::MAX }).collect();
        let polygons = Polygons {
            points: &points,
            ring_start: &ring_start,
            polygon_start: &polygon_start,
        };
        let total: usize = polygon_rings(&polygons).map(|r| r.len()).sum();

        assert_eq!(total, ring_start.len() - 1);
    }

    #[test]
    fn malformed_polygons_do_not_panic_or_hang() {
        let huge = DVec2::new(1e300, 1e300);
        let points = [
            DVec2::ZERO,
            huge,
            DVec2::new(0.0, 1e300),
            DVec2::new(f64::NAN, 0.0),
            DVec2::new(f64::INFINITY, 1.0),
            DVec2::new(0.1, 0.1),
        ];

        // A huge triangle, a ring with NaN and infinity, rings whose starts point past the points
        for (ring_start, polygon_start) in [
            (vec![0, 3], vec![0, 1]),
            (vec![2, 6], vec![0, 1]),
            (vec![10, 4], vec![0, 1]),
            (vec![9, 20], vec![0, 1]),
            (vec![0, 3], vec![0, 5]),
            // Polygons claiming every ring there could be, or running backwards
            (vec![0, 3, u32::MAX], vec![0, u32::MAX, 0]),
            (vec![0, 3, 6], vec![0, 2, 0, 2, 1]),
            (vec![0, 3], vec![u32::MAX, 0, u32::MAX]),
        ] {
            let polygons = Polygons {
                points: &points,
                ring_start: &ring_start,
                polygon_start: &polygon_start,
            };
            let _ = triangulate(&polygons);
        }
        assert_eq!(squares(DVec2::ZERO, huge, SQUARE).count(), 0);
        assert_eq!(squares(DVec2::NAN, DVec2::ONE, SQUARE).count(), 0);
        assert_eq!(crossings(DVec2::ZERO, huge, SQUARE), [0.0, 1.0]);
    }

    #[test]
    fn offsets_running_backwards_read_each_point_once() {
        // One square, its ring claimed again and again as holes (as the fuzzer's slow input: thousands of points for
        // earcut out of a hundred): read once, the square alone
        let points = [
            DVec2::new(0.5, 0.33),
            DVec2::new(0.5001, 0.33),
            DVec2::new(0.5001, 0.3301),
            DVec2::new(0.5, 0.3301),
        ];
        let ring_start = [0, 4, 0, 4, 1, 4, 0, 4];
        let polygon_start = [0, 7];
        let polygons = Polygons {
            points: &points,
            ring_start: &ring_start,
            polygon_start: &polygon_start,
        };
        let rings: Vec<&[DVec2]> = polygons.rings(0..7).collect();

        assert_eq!(rings.iter().map(|r| r.len()).sum::<usize>(), 4, "{rings:?}");
        assert_eq!(triangulate_with(&polygons, SQUARE, false).indices.len(), 6);
    }

    #[test]
    fn positions_keep_the_f64_precision() {
        let p = DVec2::new(0.512_345_678_901_234, 0.354_321_098_765_432);
        let v = Vertex::new(p, 0, 1.0);

        assert!(v.position().distance(p) < 1e-14);
    }

    #[test]
    fn each_vertex_carries_its_square_in_its_level_shared_ones_copied() {
        // A square of 0.02 over a grid of 0.01: four squares, triangles on either side of each grid line
        let points = [
            DVec2::new(0.5, 0.5),
            DVec2::new(0.52, 0.5),
            DVec2::new(0.52, 0.52),
            DVec2::new(0.5, 0.52),
        ];
        let polygons = Polygons {
            points: &points,
            ring_start: &[0, 4],
            polygon_start: &[0, 1],
        };
        let mut mesh = triangulate_in(&polygons, 0.01);
        let chunks = chunk(&mut mesh, 0.01);
        let before = mesh.vertices.len();

        levels_by_square(&mut mesh, &chunks);
        assert!(mesh.vertices.len() > before);

        // Each triangle's vertices in its own square, the bottom and top of the prism 2s and 2s + 1
        let square_of = |s: usize, range: &[u32]| range.windows(2).nth(s).map(|w| w[0] as usize..w[1] as usize);

        for s in 0..chunks.grid.len() {
            for range in [square_of(s, &chunks.top), square_of(s, &chunks.rest)]
                .into_iter()
                .flatten()
            {
                for &i in &mesh.indices[range] {
                    let level = mesh.vertices[i as usize].level;
                    let encoded = (level / 2.0).floor() as usize;

                    assert_eq!(encoded, s);
                    let part = level - 2.0 * s as f32;

                    assert!(part.abs() < 1e-6 || (part - 1.0).abs() < 1e-6);
                }
            }
        }
    }
}
