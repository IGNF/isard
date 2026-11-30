//! The fill meshes: each polygon triangulated by earcut, its triangles clipped to the grid squares, the prism's bottom
//! cap and walls added, then the triangles sorted by square (`chunk`).

use super::{Polygons, SQUARE, area, polygon_rings};
use crate::scene::pieces::{Grid, sort_by_square};
use glam::DVec2;

/// A vertex as uploaded (24 bytes): its position in two parts, its feature (its polygon's number here, which the
/// layer replaces by the polygon's feature), its level (0: bottom of the prism, 1: top)
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    /// Mercator position rounded to f32
    pub hi: [f32; 2],
    /// What the rounding left out: `hi + lo` is the f64 position
    pub lo: [f32; 2],
    /// Number of the polygon in the input, until the layer writes its feature there
    pub feature: u32,
    /// 0: bottom of the prism, 1: top (the flat fill draws only level 1)
    pub level: f32,
}

impl Vertex {
    /// A vertex at a Mercator point, its position split into `hi` and `lo`
    pub(super) fn new(m: DVec2, feature: u32, level: f32) -> Self {
        let hi = [m.x as f32, m.y as f32];
        let lo = [(m.x - f64::from(hi[0])) as f32, (m.y - f64::from(hi[1])) as f32];

        Self { hi, lo, feature, level }
    }

    /// The f64 position back
    #[must_use]
    pub fn position(&self) -> DVec2 {
        DVec2::new(
            f64::from(self.hi[0]) + f64::from(self.lo[0]),
            f64::from(self.hi[1]) + f64::from(self.lo[1]),
        )
    }
}

/// The prism of every polygon: `indices[..top]` is the top cap (also the flat fill), `indices[top..walls]` the
/// bottom cap, `indices[walls..]` the walls. The top cap uses `vertices[..top_vertices]` only: on flat ground, that
/// part is all there is to upload
#[derive(Default)]
pub struct Mesh {
    /// The vertices of the top cap first (`..top_vertices`), then those of the bottom cap and of the walls
    pub vertices: Vec<Vertex>,
    /// Triangles, three indices each, counterclockwise seen from outside the prism
    pub indices: Vec<u32>,
    /// End of the top cap in `indices`
    pub top: usize,
    /// End of the bottom cap in `indices`, start of the walls (`top` without the prism)
    pub walls: usize,
    /// Vertices the top cap uses
    pub top_vertices: usize,
    /// Mercator bounds of the points (zero when there are none)
    pub min: DVec2,
    /// Upper Mercator bound, as `min`
    pub max: DVec2,
}

/// Most points of a triangle clipped to a square: one more per side at most
const CLIPPED: usize = 8;

/// Clips a triangle to the square `[lo, hi]` (Sutherland-Hodgman, one side at a time): the points of the convex piece
/// left, and their count. On the stack: millions of triangles may be cut
fn clip(triangle: &[DVec2; 3], lo: DVec2, hi: DVec2) -> ([DVec2; CLIPPED], usize) {
    let mut out = [DVec2::ZERO; CLIPPED];

    out[..3].copy_from_slice(triangle);

    let mut n = 3;

    // Each side: the coordinate (0: x, 1: y), the bound and whether points below it are kept
    for (axis, bound, below) in [(0, lo.x, false), (0, hi.x, true), (1, lo.y, false), (1, hi.y, true)] {
        let (input, count) = (out, n);

        n = 0;

        let inside = |p: DVec2| if below { p[axis] <= bound } else { p[axis] >= bound };

        for i in 0..count {
            let (p, q) = (input[i], input[(i + 1) % count]);

            if inside(p) {
                out[n] = p;
                n += 1;
            }

            if inside(p) != inside(q) {
                let t = (bound - p[axis]) / (q[axis] - p[axis]);
                let mut x = p.lerp(q, t);

                // Exactly on the grid line: the neighbour computes the same point
                x[axis] = bound;
                out[n] = x;
                n += 1;
            }
        }

        if n == 0 {
            break;
        }
    }

    (out, n)
}

/// Most grid squares one triangle may cover (16 worlds): beyond, coordinates are garbage and the triangle is dropped
const MAX_SQUARES: i64 = 1 << 18;
/// Most grid lines one wall may cross (beyond, it is left whole)
const MAX_CROSSINGS: f64 = 4096.0;

/// Grid squares (`[lo, hi]` corners) a box touches; none for a non-finite or absurdly large box
pub(super) fn squares(min: DVec2, max: DVec2, square: f64) -> impl Iterator<Item = (DVec2, DVec2)> {
    let (i0, i1) = ((min.x / square).floor() as i64, (max.x / square).ceil() as i64);
    let (j0, j1) = ((min.y / square).floor() as i64, (max.y / square).ceil() as i64);
    let (w, h) = (i1.saturating_sub(i0).max(1), j1.saturating_sub(j0).max(1));
    let sane = min.is_finite() && max.is_finite() && w.saturating_mul(h) <= MAX_SQUARES;
    let (j1, i1) = if sane {
        (j1.max(j0 + 1), i1.max(i0 + 1))
    } else {
        (j0, i0)
    };

    (j0..j1).flat_map(move |j| {
        (i0..i1).map(move |i| {
            let lo = DVec2::new(i as f64, j as f64) * square;

            (lo, lo + square)
        })
    })
}

/// Fractions along `a` → `b` where it crosses the grid lines, with 0 and 1, in order
pub(super) fn crossings(a: DVec2, b: DVec2, square: f64) -> Vec<f64> {
    let mut t = vec![0.0, 1.0];

    for axis in 0..2 {
        let (p, q) = (a[axis], b[axis]);

        if (p - q).abs() < f64::EPSILON {
            continue;
        }

        let (lo, hi) = (p.min(q), p.max(q));

        if !(lo.is_finite() && hi.is_finite()) || (hi - lo) / square > MAX_CROSSINGS {
            continue;
        }

        let mut k = (lo / square).floor() + 1.0;

        while k * square < hi {
            t.push((k * square - p) / (q - p));
            k += 1.0;
        }
    }
    t.sort_by(f64::total_cmp);
    t.dedup();

    t
}

/// Triangulates the polygons (see the module), cut along the grid of `SQUARE`
#[must_use]
pub fn triangulate(polygons: &Polygons) -> Mesh {
    triangulate_in(polygons, SQUARE)
}

/// Squares across the extent of a fill layer when it is cut finer (`square_for`)
pub(super) const CHUNKS_ACROSS: f64 = 16.0;
/// Finest cut: `SQUARE` halved at most this many times (about 75 m at the equator)
const MAX_HALVINGS: i32 = 12;

/// Side of the squares to cut polygons within `min..max` along: `SQUARE` halved until at least `CHUNKS_ACROSS` squares
/// span their extent, so that the squares in view bound what is drawn. Its grid lines are lines of the grid of
/// `SQUARE` too: on the globe, the pieces still follow the sphere
#[must_use]
pub fn square_for(min: DVec2, max: DVec2) -> f64 {
    let extent = (max - min).max_element();

    if !extent.is_finite() || extent <= 0.0 {
        return SQUARE;
    }

    let halvings = (SQUARE * CHUNKS_ACROSS / extent)
        .log2()
        .ceil()
        .clamp(0.0, f64::from(MAX_HALVINGS));

    SQUARE / f64::from(1u32 << halvings as u32)
}

/// Triangulates the polygons (see the module), cut along the grid of `square` (`SQUARE` or a fraction of it by a
/// power of two)
#[must_use]
pub fn triangulate_in(polygons: &Polygons, square: f64) -> Mesh {
    triangulate_with(polygons, square, true)
}

/// Points of a polygon's pieces cut by the grid looked for among this many vertices added last (`cut_top_cap`)
const RECENT: usize = 64;

/// Twice the area (Mercator, squared) under which a triangle or a piece of one is dropped: degenerate
const DEGENERATE: f64 = 1e-30;

/// A wall of the prism: its ends (outwards: the inside on the left of a → b) and their top vertices, its polygon
struct Wall {
    a: DVec2,
    b: DVec2,
    ends: (u32, u32),
    polygon: u32,
}

/// Triangulates the polygons as `triangulate_in`; `prism` false: the top cap only (`indices.len() == top`), what a
/// flat fill draws. The top cap is the same either way.
///
/// Four steps over the same vertex numbering: (1) each polygon's rings become the top vertices, earcut's triangles
/// and, for the prism, the walls to build (`top_vertices`); (2) those triangles are clipped to the grid squares, the
/// top cap (`cut_top_cap`); (3) the bottom cap copies the top one at level 0, turned the other way (`add_bottom_cap`);
/// (4) the walls are cut at the grid lines and stood on the rings' vertices (`add_walls`).
#[must_use]
pub fn triangulate_with(polygons: &Polygons, square: f64, prism: bool) -> Mesh {
    let square = if square.is_finite() && square > 0.0 {
        square.min(SQUARE)
    } else {
        SQUARE
    };
    let mut mesh = Mesh {
        min: DVec2::INFINITY,
        max: DVec2::NEG_INFINITY,
        ..Mesh::default()
    };
    let mut walls: Vec<Wall> = Vec::new();
    let (caps, mut exact) = top_vertices(&mut mesh, polygons, prism.then_some(&mut walls));

    cut_top_cap(&mut mesh, &mut exact, caps, square);
    mesh.top = mesh.indices.len();
    mesh.top_vertices = mesh.vertices.len();
    mesh.walls = mesh.top;
    if prism {
        let lift = add_bottom_cap(&mut mesh);

        mesh.walls = mesh.indices.len();
        add_walls(&mut mesh, walls, lift, square);
    }
    if mesh.vertices.is_empty() {
        mesh.min = DVec2::ZERO;
        mesh.max = DVec2::ZERO;
    }

    mesh
}

/// Step 1: each polygon's rings' points as top vertices of the mesh (its bounds grown over them), the walls along
/// them if `walls` is given. Returns earcut's triangles, as indices into those vertices (counterclockwise), and the
/// vertices' points in f64
fn top_vertices(
    mesh: &mut Mesh,
    polygons: &Polygons,
    mut walls: Option<&mut Vec<Wall>>,
) -> (Vec<[u32; 3]>, Vec<DVec2>) {
    let mut caps: Vec<[u32; 3]> = Vec::new();
    let mut exact: Vec<DVec2> = Vec::new();
    // Earcut and its arrays, reused from one polygon to the next: the polygon's points (`all`), relative to the first
    let mut earcut = earcut::Earcut::new();
    let mut flat: Vec<[f64; 2]> = Vec::new();
    let mut holes: Vec<u32> = Vec::new();
    let mut triangles: Vec<u32> = Vec::new();
    let mut all: Vec<DVec2> = Vec::new();

    for (p, rings) in polygon_rings(polygons).enumerate() {
        let first = rings.start;

        flat.clear();
        holes.clear();
        all.clear();

        let base = mesh.vertices.len() as u32;

        for (r, points) in rings.clone().zip(polygons.rings(rings)) {
            if points.len() < 3 {
                continue;
            }
            if r > first {
                holes.push(all.len() as u32);
            }

            let start = base + all.len() as u32;

            all.extend_from_slice(points);
            if let Some(walls) = walls.as_deref_mut() {
                push_walls(walls, points, start, r == first, p as u32);
            }
            for &a in points {
                mesh.min = mesh.min.min(a);
                mesh.max = mesh.max.max(a);
            }
        }
        if all.len() < 3 {
            continue;
        }
        mesh.vertices.extend(all.iter().map(|&q| Vertex::new(q, p as u32, 1.0)));
        exact.extend_from_slice(&all);

        // Relative to the first point: earcut works in f64 but its predicates like small numbers
        let origin = all[0];

        flat.extend(all.iter().map(|&q| (q - origin).to_array()));
        earcut.earcut(flat.iter().copied(), &holes, &mut triangles);

        for t in triangles.as_chunks::<3>().0 {
            let [a, b, c] = [t[0], t[1], t[2]].map(|i| all[i as usize]);
            // Counterclockwise: the top cap faces up
            let [i, j, k] = t.map(|i| base + i);

            caps.push(if (b - a).perp_dot(c - a) >= 0.0 {
                [i, j, k]
            } else {
                [i, k, j]
            });
        }
    }

    (caps, exact)
}

/// The walls along a ring (`outer`: the polygon's first; `start`: the top vertex of its first point), turned
/// outwards: away from the polygon's inside (outside of a hole)
fn push_walls(walls: &mut Vec<Wall>, points: &[DVec2], start: u32, outer: bool, polygon: u32) {
    let n = points.len();
    let counterclockwise = area(points) > 0.0;

    for i in 0..n {
        let (a, b) = (points[i], points[(i + 1) % n]);
        let ends = (start + i as u32, start + ((i + 1) % n) as u32);

        // With the inside on the left of a → b (counterclockwise outer ring, clockwise hole), the outward normal is
        // (dy, -dx): the order the wall triangles assume (`add_walls`)
        walls.push(if outer == counterclockwise {
            Wall { a, b, ends, polygon }
        } else {
            Wall {
                a: b,
                b: a,
                ends: (ends.1, ends.0),
                polygon,
            }
        });
    }
}

/// Step 2: the top cap, earcut's triangles (`caps`, polygon after polygon) cut along the grid of `square` into the
/// mesh's indices, the points the cut adds pushed onto its vertices and onto `exact`.
///
/// The vertices added by the pieces of the current polygon start at `added`; the points of a piece are looked for
/// among the last `RECENT` of them only (a polygon cut into thousands of pieces stays linear)
fn cut_top_cap(mesh: &mut Mesh, exact: &mut Vec<DVec2>, caps: Vec<[u32; 3]>, square: f64) {
    let mut added = exact.len();
    let mut polygon = u32::MAX;

    for t in caps {
        let corners = t.map(|i| exact[i as usize]);
        let feature = mesh.vertices[t[0] as usize].feature;

        if feature != polygon {
            polygon = feature;
            added = exact.len();
        }

        let recent = exact.len().saturating_sub(RECENT);
        let min = corners[0].min(corners[1]).min(corners[2]);
        let max = corners[0].max(corners[1]).max(corners[2]);
        // Inside one square (most triangles of small polygons): as it is, without clipping
        let mut cells = squares(min, max, square);

        if cells.next().is_some() && cells.next().is_none() {
            if area(&corners).abs() >= DEGENERATE {
                mesh.indices.extend(t);
            }
            continue;
        }

        for (lo, hi) in squares(min, max, square) {
            let (points, n) = clip(&corners, lo, hi);
            let piece = &points[..n];

            if piece.len() < 3 || area(piece).abs() < DEGENERATE {
                continue;
            }

            // A convex piece: a fan of its points, still counterclockwise. A corner of the triangle is its vertex, a
            // point on a grid line the one of the piece next to it if it was just added
            let mut fan = [0u32; CLIPPED];

            for (k, &q) in piece.iter().enumerate() {
                fan[k] = if let Some(c) = corners.iter().position(|&corner| corner == q) {
                    t[c]
                } else if let Some(i) = (recent.max(added)..exact.len()).rev().find(|&i| exact[i] == q) {
                    i as u32
                } else {
                    mesh.vertices.push(Vertex::new(q, feature, 1.0));
                    exact.push(q);

                    exact.len() as u32 - 1
                };
            }

            for k in 1..piece.len() - 1 {
                mesh.indices.extend([fan[0], fan[k], fan[k + 1]]);
            }
        }
    }
}

/// Step 3: the bottom cap faces down, the top cap's triangles the other way round, on copies of its vertices at
/// level 0. Returns how far the copies lie from their vertex (`top_vertices`)
fn add_bottom_cap(mesh: &mut Mesh) -> u32 {
    let lift = mesh.top_vertices as u32;

    mesh.vertices.extend_from_within(..mesh.top_vertices);
    for v in &mut mesh.vertices[mesh.top_vertices..] {
        v.level = 0.0;
    }
    mesh.indices.extend_from_within(..mesh.top);
    for t in mesh.indices[mesh.top..].as_chunks_mut::<3>().0 {
        *t = [t[0] + lift, t[2] + lift, t[1] + lift];
    }

    lift
}

/// Step 4: the walls, two triangles per piece between grid lines, from the top vertices to their copies below
/// (`bottom`: the copy at `+ lift` for a ring vertex, the next vertex for one added on a grid line)
fn add_walls(mesh: &mut Mesh, walls: Vec<Wall>, lift: u32, square: f64) {
    let bottom = |top: u32| if top < lift { top + lift } else { top + 1 };

    for Wall { a, b, ends, polygon } in walls {
        // Split where they cross the grid lines, as the caps are: the walls meet the caps vertex to vertex. Each
        // point of the wall: its top vertex (the bottom one follows it)
        let cuts = crossings(a, b, square);
        let mut previous = ends.0;

        for (k, w) in cuts.windows(2).enumerate() {
            let next = if k + 2 == cuts.len() {
                ends.1
            } else {
                let v = mesh.vertices.len() as u32;
                let m = a.lerp(b, w[1]);

                mesh.vertices
                    .extend([Vertex::new(m, polygon, 1.0), Vertex::new(m, polygon, 0.0)]);

                v
            };

            mesh.indices
                .extend([bottom(previous), bottom(next), next, bottom(previous), next, previous]);
            previous = next;
        }
    }
}

/// The triangles of a fill mesh sorted by square of a grid, the top cap first: only the squares in view are drawn
pub struct Chunks {
    /// The squares the triangles are sorted by
    pub grid: Grid,
    /// Indices of square `s` in the top cap: `indices[top[s] .. top[s + 1]]`
    pub top: Vec<u32>,
    /// The same for the bottom cap and the walls, after the top cap
    pub rest: Vec<u32>,
}

/// Sorts the triangles of a mesh cut along `square` (`triangulate_in`) by square, the top cap and the rest each on
/// their own, keeping their order within a square: triangles of different squares never overlap, so a fill draws the
/// same. Every triangle lies in its square (a wall on its border), so the squares in view bound what is drawn
#[must_use]
pub fn chunk(mesh: &mut Mesh, square: f64) -> Chunks {
    let min = (mesh.min / square).floor() * square;
    let grid = if min.is_finite() && mesh.max.is_finite() {
        Grid::over(min, mesh.max, square)
    } else {
        Grid::over(DVec2::ZERO, DVec2::ZERO, 1.0)
    };
    let squares = grid.len();
    let (top, end) = (mesh.top, mesh.indices.len() / 3 * 3);
    let mut sort = |range: std::ops::Range<usize>| -> Vec<u32> {
        let triangles = &mesh.indices[range.clone()];
        let square_of: Vec<u32> = triangles
            .as_chunks::<3>()
            .0
            .iter()
            .map(|t| {
                let c = t.iter().map(|&i| mesh.vertices[i as usize].position()).sum::<DVec2>() / 3.0;

                grid.square(c)
            })
            .collect();
        let (order, start) = sort_by_square(&square_of, squares);
        let mut sorted = Vec::with_capacity(triangles.len());

        for &t in &order {
            let t = t as usize * 3;

            sorted.extend_from_slice(&triangles[t..t + 3]);
        }
        mesh.indices[range.clone()].copy_from_slice(&sorted);

        start.into_iter().map(|s| s * 3 + range.start as u32).collect()
    };
    let top_start = sort(0..top);
    let rest = sort(top..end);

    Chunks {
        grid,
        top: top_start,
        rest,
    }
}

/// The square of each vertex written into its level after `chunk`: `level + 2 × square`, each vertex its square's own
/// (one shared by triangles of two squares copied for each), so that a prism takes the heights of the ground under
/// its square (`2 × square` its bottom, `2 × square + 1` its top). Exact in an f32 up to 2^23 squares
pub fn levels_by_square(mesh: &mut Mesh, chunks: &Chunks) {
    let mut copies: Vec<Vertex> = Vec::with_capacity(mesh.vertices.len());
    // Each vertex's copy in the square last seen using it: (square, copy)
    let mut copy_of = vec![(u32::MAX, 0u32); mesh.vertices.len()];
    let ranges =
        |starts: &[u32]| -> Vec<(usize, usize)> { starts.windows(2).map(|w| (w[0] as usize, w[1] as usize)).collect() };
    let (top, rest) = (ranges(&chunks.top), ranges(&chunks.rest));

    for (square, (a, b)) in top.iter().zip(&rest).enumerate() {
        let square = square as u32;

        for at in (a.0..a.1).chain(b.0..b.1) {
            let index = mesh.indices[at] as usize;
            let Some(&(seen, copy)) = copy_of.get(index) else {
                continue;
            };

            mesh.indices[at] = if seen == square {
                copy
            } else {
                let mut vertex = mesh.vertices[index];

                vertex.level += 2.0 * square as f32;
                copies.push(vertex);

                let copy = (copies.len() - 1) as u32;

                copy_of[index] = (square, copy);

                copy
            };
        }
    }
    mesh.vertices = copies;
}
