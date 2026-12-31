//! Extruded polygons (buildings): a roof per polygon (flat, or of a shape: `roofs`) and a shaded wall along every
//! edge, then the blocks sorted by square of their centroids (`chunk_blocks`); the layer holding
//! them (`layer`), drawn by any backend from its draw list.

#[cfg(isard_api)]
pub mod api;
mod layer;
mod roofs;

pub use layer::{BlockUniforms, ExtrusionLayer};
pub use roofs::RoofShape;

use glam::{DVec2, DVec3};
use isard_geodesy::crs::{WEB_MERCATOR_WORLD, web_mercator_metres_at};
use isard_graphic_engine::scene::pieces::{Grid, sort_by_square};
use isard_graphic_engine::scene::shapes::{Polygons, area, polygon_rings};
use roofs::{Roof, RoofFace};

/// A vertex of an extruded polygon (40 bytes): its position and its polygon's centroid relative to the layer origin,
/// its feature (its polygon's number here, which the layer replaces by the polygon's feature), its level (0: foot of
/// a wall, 1: top of a wall, 2: roof, 3: gable wall), its shade (the light on its face), how far along its wall it
/// lies, and its roof's
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Block {
    /// Position relative to the layer origin, Mercator
    pub offset: [f32; 2],
    /// Its polygon's centroid relative to the layer origin, Mercator (where the height is read)
    pub centroid: [f32; 2],
    /// Number of the polygon in the input, until the layer writes its feature there
    pub feature: u32,
    /// 0: foot of a wall, 1: top of a wall, 2: roof, 3: gable wall (between the walls' top and the roof)
    pub level: f32,
    /// Light on its face, 1 on the flat roofs, 0.72 to 0.92 on the walls
    pub shade: f32,
    /// Mercator distance along its wall's line from a multiple of `ALONG_STEP` (0 on the roofs): where the windows'
    /// bays fall at night, the same wherever the view or the tile cutting the wall is
    pub along: f32,
    /// How far under its roof's top it lies and how high its roof stands over the walls' top (metres; 0, 0: a flat
    /// roof). The layer fits the roof into the building's height
    pub roof: [f32; 2],
}

/// The roofs of polygons extruded: per polygon, its shape's number (`RoofShape::number`; 0 or missing: flat;
/// `GENERATED_ROOF`: as its outline makes it, `roofs::generated`), its height (metres; not a number or missing: as its
/// slopes make it) and, for a building a tile cuts, its whole outline (the roof is built over it, then cut to the tile:
/// its ridges go on in the next tile); the metres per Mercator unit where they stand (the page knows its tile's
/// latitude)
#[derive(Clone, Copy, Debug, Default)]
pub struct Roofs<'a> {
    /// Shape of each polygon's roof
    pub shapes: &'a [u8],
    /// Height of each polygon's roof
    pub heights: &'a [f32],
    /// The whole outlines of the buildings cut, one after the other (Mercator)
    pub outlines: &'a [DVec2],
    /// Where each polygon's whole outline starts in `outlines`, and the end (an empty one: the polygon is whole)
    pub outline_start: &'a [u32],
    /// Metres per Mercator unit (0: no roof can be built)
    pub metres: f64,
}

impl Roofs<'_> {
    /// Polygon `p`'s whole outline, if it was cut
    fn outline(&self, p: usize) -> Option<&[DVec2]> {
        let start = *self.outline_start.get(p)? as usize;
        let end = *self.outline_start.get(p + 1)? as usize;

        self.outlines.get(start..end).filter(|o| o.len() >= 3)
    }

    /// Polygon `p`'s sloped roof over `outline` (its whole outline, or its outer ring), if its shape has one and it
    /// can be built there
    fn sloped(&self, p: usize, outline: &[DVec2]) -> Option<Roof> {
        let shape = match self.shapes.get(p) {
            Some(&GENERATED_ROOF) => roofs::generated(outline, self.metres),
            Some(&n) => RoofShape::from_number(n)?,
            None => return None,
        };
        let height = self.heights.get(p).map(|&h| f64::from(h)).filter(|h| h.is_finite());

        roofs::roof(outline, shape, self.metres, height)
    }
}

/// The shape and the height of each polygon's roof (`Roofs::shapes`, `Roofs::heights`) from those of its feature:
/// `feature` each polygon's, `names` each feature's roof as the style names it (none: all flat), `heights` each
/// feature's (metres; missing: as its slopes make it)
#[must_use]
pub fn roofs_of_features(feature: &[u32], names: &[String], heights: &[f32]) -> (Vec<u8>, Vec<f32>) {
    if names.is_empty() {
        return (Vec::new(), Vec::new());
    }

    let shapes: Vec<u8> = names.iter().map(|name| super::roof_of_style(name)).collect();

    feature
        .iter()
        .map(|&f| {
            let f = f as usize;

            (
                shapes.get(f).copied().unwrap_or(0),
                heights.get(f).copied().unwrap_or(f32::NAN),
            )
        })
        .unzip()
}

/// A polygon's roof generated from its outline (`Roofs::shapes`)
pub const GENERATED_ROOF: u8 = 255;

/// Metres per Mercator unit at the middle of the points' latitudes (a batch spanning a country errs by a few
/// hundredths); 0 for none
#[must_use]
pub fn metres_per_unit(points: &[DVec2]) -> f64 {
    let (north, south) = points
        .iter()
        .fold((f64::MAX, f64::MIN), |(n, s), p| (n.min(p.y), s.max(p.y)));

    if north > south {
        return 0.0;
    }

    web_mercator_metres_at(f64::midpoint(north, south))
}

/// The steps the distances along the walls are counted from (Mercator, some 10 km at the equator): small numbers,
/// exact in 32 bits, the same for a wall in any tile (but one cut across a step, rarely)
pub const ALONG_STEP: f64 = 1.0 / 4096.0;

/// Extruded polygons: roofs then walls, as indexed triangles, polygon after polygon
#[derive(Default)]
pub struct Blocks {
    /// Every vertex, roofs sharing theirs, walls with four each
    pub vertices: Vec<Block>,
    /// Triangles, three indices each
    pub indices: Vec<u32>,
    /// The indices of each polygon extruded (`first..end`), its centroid (Mercator) and how far its points lie from
    /// it at most (until `chunk_blocks` sorts the indices)
    pub parts: Vec<(u32, u32, DVec2, f64)>,
}

/// Light on the walls: from the north-west and above (x east, y south)
const LIGHT: DVec2 = DVec2::new(-std::f64::consts::FRAC_1_SQRT_2, -std::f64::consts::FRAC_1_SQRT_2);

/// Extrudes polygons (buildings): a roof per polygon (earcut, holes included) and a wall along every edge of its
/// rings, shaded by the side it faces. Positions relative to `origin`.
#[must_use]
pub fn extrude(polygons: &Polygons, origin: DVec2) -> Blocks {
    extrude_in(polygons, origin, None, Roofs::default())
}

/// `extrude` of polygons cut to a tile (`tile`: its corners, Mercator): no wall along the tile's edges, where a
/// building cut there goes on in the next tile; their `roofs` (a polygon with a courtyard, cut by the tile or whose
/// roof cannot be built over its outline keeps a flat one)
#[must_use]
pub fn extrude_in(polygons: &Polygons, origin: DVec2, tile: Option<[DVec2; 2]>, roofs: Roofs) -> Blocks {
    let mut out = Blocks::default();

    extrude_into(&mut out, polygons, origin, tile, roofs);

    out
}

/// `extrude_in` added to `out`: its indices after its vertices, its polygons numbered from 0 (a vector tile's
/// sublayers one after the other in the same arrays, not copied from one to the next)
pub fn extrude_into(out: &mut Blocks, polygons: &Polygons, origin: DVec2, tile: Option<[DVec2; 2]>, roofs: Roofs) {
    // Room for them at once, about: a city's tile holds tens of megabytes of blocks, their arrays then grown by a
    // quarter at most (`room`) rather than doubled, a copy as large as them held while they move
    let points = point_count(polygons);

    out.vertices.reserve(points * VERTICES_PER_POINT);
    out.indices.reserve(points * INDICES_PER_POINT);

    // Earcut and its arrays, reused from one flat roof to the next
    let mut earcut = earcut::Earcut::new();
    let mut all: Vec<DVec2> = Vec::new();
    let mut flat: Vec<[f64; 2]> = Vec::new();
    let mut holes: Vec<u32> = Vec::new();
    let mut triangles: Vec<u32> = Vec::new();
    let f32s = |p: DVec2| [p.x as f32, p.y as f32];

    for (p, rings) in polygon_rings(polygons).enumerate() {
        let rings: Vec<&[DVec2]> = polygons.rings(rings).filter(|r| r.len() >= 3).collect();
        let Some(outer) = rings.first() else {
            continue;
        };
        let first_index = out.indices.len() as u32;
        // The whole building's outline: its roof built over it then cut to the tile; a building cut without it keeps a
        // flat roof (its ridges would stop at the tile's edge), as one with a courtyard
        let whole = roofs.outline(p);
        // The relief is read at the centroid: the whole building's, for its parts in two tiles to stand at one height
        let building = whole.unwrap_or(outer);
        let centroid = building.iter().sum::<DVec2>() / building.len() as f64;
        let radius = outer.iter().map(|q| q.distance(centroid)).fold(0.0, f64::max);
        let cut = whole.is_none() && tile.is_some_and(|t| outer.iter().any(|&q| on_tile_edge(q, t)));
        let sloped = if rings.len() == 1 && !cut {
            roofs.sloped(p, building)
        } else {
            None
        };
        let peak = sloped.as_ref().map_or(0.0, |r| r.peak as f32);
        // At most: four vertices and six indices a wall, and its roof's faces (each a corner more a side of the tile
        // cutting it), or a flat roof's points and triangles
        let edges: usize = rings.iter().map(|r| r.len()).sum();
        let roof = sloped.as_ref().map_or(edges + 2 * rings.len(), |r| {
            r.faces.iter().chain(&r.gables).map(|f| f.points.len() + 4).sum()
        });

        room(&mut out.vertices, 4 * edges + roof);
        room(&mut out.indices, 6 * edges + 3 * roof);

        let centroid_offset = f32s(centroid - origin);
        let vertex = |m: DVec2, level: f32, shade: f32, along: f64| Block {
            offset: f32s(m - origin),
            centroid: centroid_offset,
            feature: p as u32,
            level,
            shade,
            along: along as f32,
            roof: [peak, peak],
        };

        if let Some(sloped) = &sloped {
            // Cut to the tile when built over the whole building
            push_sloped_roof(out, sloped, whole.and(tile), peak, vertex);
        } else {
            // A flat roof: earcut over its rings (one, a courtyard making it two or more)
            all.clear();
            flat.clear();
            holes.clear();

            for (k, ring) in rings.iter().enumerate() {
                if k > 0 {
                    holes.push(all.len() as u32);
                }
                all.extend_from_slice(ring);
            }

            let base = all[0];

            flat.extend(all.iter().map(|&q| (q - base).to_array()));
            earcut.earcut(flat.iter().copied(), &holes, &mut triangles);

            let start = out.vertices.len() as u32;
            let at = |i: u32| all[i as usize].extend(0.0);

            out.vertices.extend(all.iter().map(|&m| vertex(m, 2.0, 1.0, 0.0)));
            // Earcut's triangles turned to look up, whichever way its rings turn
            out.indices.extend(triangles.as_chunks::<3>().0.iter().flat_map(|t| {
                outward(
                    [start + t[0], start + t[1], start + t[2]],
                    [at(t[0]), at(t[1]), at(t[2])],
                    DVec3::Z,
                )
            }));
        }

        push_walls(out, &rings, tile, vertex);
        out.parts
            .push((first_index, out.indices.len() as u32, centroid, radius_of(radius)));
    }
}

/// A sloped roof's faces and gable walls, cut to `tile` if given (a roof built over the whole of a building the tile
/// cuts). `vertex` makes a vertex of the polygon (position, level, shade, distance along), its roof `peak` high
fn push_sloped_roof(
    out: &mut Blocks,
    roof: &Roof,
    tile: Option<[DVec2; 2]>,
    peak: f32,
    vertex: impl Fn(DVec2, f32, f32, f64) -> Block,
) {
    let face_vertex = |(m, down): (DVec2, f64), level: f32, shade: f32| Block {
        roof: [down as f32, peak],
        ..vertex(m, level, shade, 0.0)
    };
    let cut_to = |face: &RoofFace| match tile {
        Some(tile) => clip_to(&face.points, tile),
        None => face.points.clone(),
    };

    for face in &roof.faces {
        push_face(out, (&cut_to(face), face.normal), |q| {
            face_vertex(q, 2.0, roof_shade(face))
        });
    }
    for gable in &roof.gables {
        let light = wall_shade(DVec2::new(gable.normal.x, gable.normal.y));

        push_face(out, (&cut_to(gable), gable.normal), |q| face_vertex(q, 3.0, light));
    }
}

/// The vertices and indices of blocks reserved per point of their polygons: four vertices and six indices a wall, a
/// roof's faces some two vertices and four indices a point more (a city's tile of generated roofs: 6.1 and 9.4), with
/// room to spare: memory reserved and never written costs little, a copy of the arrays grown at the end costs them
/// whole
const VERTICES_PER_POINT: usize = 8;
const INDICES_PER_POINT: usize = 12;

/// Room in `v` for `more` items: at least a quarter of its length more when it grows, not double
fn room<T>(v: &mut Vec<T>, more: usize) {
    if v.capacity() - v.len() < more {
        v.reserve_exact(more.max(v.len() / 4));
    }
}

/// The points of polygons' rings, no more than they hold
fn point_count(polygons: &Polygons) -> usize {
    let at = |k: usize| polygons.ring_start.get(k).map_or(0, |&s| s as usize);

    polygon_rings(polygons)
        .map(|r| at(r.end).saturating_sub(at(r.start)))
        .sum::<usize>()
        .min(polygons.points.len())
}

/// How far a polygon reaches from its centroid (its holes no further than its outer ring), 0 if not a number
fn radius_of(radius: f64) -> f64 {
    if radius.is_finite() { radius } else { 0.0 }
}

/// Whether two Mercator coordinates are the same line of a tile's edge (a point there rounded at most this far off)
fn near(u: f64, v: f64) -> bool {
    (u - v).abs() <= 1e-12
}

/// Whether a point lies on one of a tile's edges (`tile`: its corners)
fn on_tile_edge(q: DVec2, [min, max]: [DVec2; 2]) -> bool {
    near(q.x, min.x) || near(q.x, max.x) || near(q.y, min.y) || near(q.y, max.y)
}

/// The light on a wall facing `normal` (horizontal, unit): 0.72 to 0.92, the brightest facing the light (isard's own
/// numbers, by eye, as `roof_shade`'s)
fn wall_shade(normal: DVec2) -> f32 {
    (0.72 + 0.2 * normal.dot(LIGHT).max(0.0)) as f32
}

/// The light on a roof's face: 1 on a flat one, a slope a little brighter facing the light than away from it
fn roof_shade(face: &RoofFace) -> f32 {
    let n = face.normal;

    (0.8 + 0.2 * n.z + 0.15 * DVec2::new(n.x, n.y).dot(LIGHT)).clamp(0.6, 1.0) as f32
}

/// Triangle `[a, b, c]` turned out the way its face looks (`normal`), as the engines take a face's front (`Winding` of
/// the blocks: counterclockwise on screen). Its points: Mercator x and y (y south), and any measure up (a height, a
/// wall's level): a positive scale of the axes keeps which way round a flat face's triangle turns against its normal
fn outward([a, b, c]: [u32; 3], points: [DVec3; 3], normal: DVec3) -> [u32; 3] {
    let [p, q, r] = points;

    if (q - p).cross(r - p).dot(normal) > 0.0 {
        [a, c, b]
    } else {
        [a, b, c]
    }
}

/// A convex face (its points with their depth under the roof's top) as a fan of triangles, `vertex` making each of
/// its points' vertices
fn push_face(out: &mut Blocks, (points, normal): (&[(DVec2, f64)], DVec3), vertex: impl Fn((DVec2, f64)) -> Block) {
    let first = out.vertices.len() as u32;
    let last = points.len().saturating_sub(1) as u32;
    // Up: the height under the roof's top taken away
    let at = |k: usize| points.get(k).map_or(DVec3::ZERO, |&(m, down)| m.extend(-down));

    out.vertices.extend(points.iter().map(|&q| vertex(q)));
    out.indices.extend((1..last).flat_map(|k| {
        let k = k as usize;

        outward(
            [first, first + k as u32, first + k as u32 + 1],
            [at(0), at(k), at(k + 1)],
            normal,
        )
    }));
}

/// A convex face cut to a tile (`[min, max]`, Mercator): its points inside kept, those where its edges cross the
/// tile's sides added, their depth under the roof's top along (a face is flat: linear across it)
fn clip_to(points: &[(DVec2, f64)], [min, max]: [DVec2; 2]) -> Vec<(DVec2, f64)> {
    // Each side as the half-plane where `n·p + c` is at most 0
    let sides = [
        (DVec2::NEG_X, min.x),
        (DVec2::X, -max.x),
        (DVec2::NEG_Y, min.y),
        (DVec2::Y, -max.y),
    ];
    let mut face = points.to_vec();

    for (n, c) in sides {
        let value = |p: DVec2| n.dot(p) + c;
        let mut kept = Vec::with_capacity(face.len() + 1);

        for i in 0..face.len() {
            let ((p, dp), (q, dq)) = (face[i], face[(i + 1) % face.len()]);
            let (vp, vq) = (value(p), value(q));

            if vp <= 0.0 {
                kept.push((p, dp));
            }
            if (vp < 0.0) != (vq < 0.0) {
                let t = vp / (vp - vq);

                kept.push((p + (q - p) * t, dp + (dq - dp) * t));
            }
        }
        face = kept;
    }

    face
}

/// The walls of one extruded polygon: a quad along every edge of its rings, each with its own four vertices (flat
/// shading), shaded by the side it faces, its distances along its line counted from the step of `ALONG_STEP` before
/// its start. `vertex` makes a vertex of the polygon (position, level, shade, distance along)
fn push_walls(
    out: &mut Blocks,
    rings: &[&[DVec2]],
    tile: Option<[DVec2; 2]>,
    vertex: impl Fn(DVec2, f32, f32, f64) -> Block,
) {
    // An edge along one of the tile's edges (both its ends there)
    let on_edge = |a: DVec2, b: DVec2| {
        tile.is_some_and(|[min, max]| {
            [min.x, max.x].iter().any(|&x| near(a.x, x) && near(b.x, x))
                || [min.y, max.y].iter().any(|&y| near(a.y, y) && near(b.y, y))
        })
    };

    for (k, ring) in rings.iter().enumerate() {
        // Outward normal: the inside is on the left of a counterclockwise outer ring and of a clockwise hole
        let sign = if (area(ring) > 0.0) == (k == 0) { 1.0 } else { -1.0 };

        for i in 0..ring.len() {
            let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
            let side = b - a;

            if side.length_squared() == 0.0 || on_edge(a, b) {
                continue;
            }

            let normal = DVec2::new(side.y, -side.x).normalize() * sign;
            let shade = wall_shade(normal);
            let s = out.vertices.len() as u32;
            // Distances along the wall's line, from the step before its start
            let along = a.dot(side.normalize());
            let from = along - (along / ALONG_STEP).floor() * ALONG_STEP;
            let to = from + side.length();

            out.vertices.extend([
                vertex(a, 0.0, shade, from),
                vertex(b, 0.0, shade, to),
                vertex(b, 1.0, shade, to),
                vertex(a, 1.0, shade, from),
            ]);
            // Turned to look out, whichever way the ring turns: a clipping volume's cut shows the insides from behind
            // (`section` in `view.wgsl`)
            let (low, high) = (|m: DVec2| m.extend(0.0), |m: DVec2| m.extend(1.0));
            let out_of = normal.extend(0.0);

            out.indices
                .extend(outward([s, s + 1, s + 2], [low(a), low(b), high(b)], out_of));
            out.indices
                .extend(outward([s, s + 2, s + 3], [low(a), high(b), high(a)], out_of));
        }
    }
}

/// Squares of the culling grid of extruded blocks along the longer side of their extent
const BLOCK_SQUARES_ACROSS: f64 = 32.0;
/// Smallest square of that grid, Mercator (about 100 m at the equator)
const MIN_BLOCK_SQUARE: f64 = 100.0 / WEB_MERCATOR_WORLD;

/// The blocks sorted by square of a grid over their centroids, as `chunk` does for fills: only the squares in view
/// are drawn
pub struct BlockChunks {
    /// The squares the blocks are sorted by
    pub grid: Grid,
    /// Indices of square `s`: `indices[start[s] .. start[s + 1]]`
    pub start: Vec<u32>,
    /// How far a block reaches out of its centroid at most (Mercator): the margin of the squares in view
    pub reach: f64,
}

/// Sorts the indices of extruded blocks by square of their polygon's centroid, each polygon's triangles kept together
/// and the polygons in their order within a square
#[must_use]
pub fn chunk_blocks(blocks: &mut Blocks) -> BlockChunks {
    let (min, max) = blocks
        .parts
        .iter()
        .map(|p| p.2)
        .filter(|c| c.is_finite())
        .fold((DVec2::INFINITY, DVec2::NEG_INFINITY), |(a, b), c| (a.min(c), b.max(c)));
    let extent = (max - min).max_element();
    let grid = Grid::over(min, max, (extent / BLOCK_SQUARES_ACROSS).max(MIN_BLOCK_SQUARE));
    let square_of: Vec<u32> = blocks.parts.iter().map(|p| grid.square(p.2)).collect();
    let (order, part_start) = sort_by_square(&square_of, grid.len());
    // The parts in their new order, and where each one starts
    let mut indices = Vec::with_capacity(blocks.indices.len());
    let mut at = Vec::with_capacity(order.len() + 1);

    for &k in &order {
        at.push(indices.len() as u32);

        let (first, end, _, _) = blocks.parts[k as usize];

        indices.extend_from_slice(&blocks.indices[first as usize..end as usize]);
    }
    at.push(indices.len() as u32);

    let start = part_start.iter().map(|&p| at[p as usize]).collect();

    blocks.indices = indices;

    let reach = blocks.parts.iter().map(|p| p.3).fold(0.0, f64::max);

    // Their ranges were those of the indices before
    blocks.parts.clear();

    BlockChunks { grid, start, reach }
}

/// Tests of the extruded blocks: their roofs and walls, their chunks by square, cut by a tile.
#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn extruded_blocks_have_a_roof_and_walls() {
        let (points, ring_start, polygon_start) = square_with_hole(1e-4);
        let polygons = Polygons {
            points: &points,
            ring_start: &ring_start,
            polygon_start: &polygon_start,
        };
        let b = extrude(&polygons, DVec2::new(0.5, 0.33));

        // 8 roof triangles (a square ring around a hole), 8 walls of 2 triangles
        assert_eq!(b.indices.len(), 8 * 3 + 8 * 6);

        let walls: Vec<_> = b.vertices.iter().filter(|v| v.level == 0.0).collect();

        assert_eq!(walls.len(), 16);

        // The walls facing north and west are lit, the others not (outside and in the hole: 4 walls, 2 feet each)
        let lit = b.vertices.iter().filter(|v| v.level == 0.0 && v.shade > 0.75).count();

        assert_eq!(lit, 8);
    }

    /// Each triangle of `b` turned out as the engines take a face's front: its corners' turn against its face's way out
    /// (up for a roof, away from the block's centroid for a wall), `level` as the measure up
    fn turned_out(b: &Blocks) -> bool {
        b.indices.as_chunks::<3>().0.iter().all(|t| {
            let [p, q, r] = [0, 1, 2].map(|k| {
                let v = &b.vertices[t[k] as usize];

                DVec3::new(
                    f64::from(v.offset[0]),
                    f64::from(v.offset[1]),
                    f64::from(v.level.min(1.0)),
                )
            });
            let roof = [p, q, r].iter().all(|v| v.z > 0.99);
            let centroid = b.vertices[t[0] as usize].centroid;
            let middle = (p + q + r) / 3.0;
            let out = if roof {
                DVec3::Z
            } else {
                DVec3::new(
                    middle.x - f64::from(centroid[0]),
                    middle.y - f64::from(centroid[1]),
                    0.0,
                )
            };

            (q - p).cross(r - p).dot(out) < 0.0
        })
    }

    #[test]
    fn a_block_turns_out_whichever_way_its_ring_turns() {
        let s = 1e-4;
        let o = DVec2::new(0.5, 0.33);
        let square = [o, o + DVec2::new(s, 0.0), o + DVec2::new(s, s), o + DVec2::new(0.0, s)];
        let mut reversed = square;

        reversed.reverse();

        for ring in [square, reversed] {
            let polygons = Polygons {
                points: &ring,
                ring_start: &[0, 4],
                polygon_start: &[0, 1],
            };
            let b = extrude(&polygons, o);

            assert_eq!(b.indices.len(), 2 * 3 + 4 * 6);
            assert!(turned_out(&b), "a ring turned {:?}", area(&ring).signum());
        }
    }

    #[test]
    fn blocks_are_sorted_by_square_polygon_by_polygon() {
        // A row of 40 small squares 60 m apart, from east to west (none on a side of the 100 m squares)
        let step = 60.0 / WEB_MERCATOR_WORLD;
        let (mut points, mut ring_start, mut polygon_start) = (Vec::new(), vec![0u32], vec![0u32]);

        for k in (0..40).rev() {
            let p = DVec2::new(0.5 + f64::from(k) * step, 0.33);
            let s = step * 0.4;

            points.extend([p, p + DVec2::new(s, 0.0), p + DVec2::new(s, s), p + DVec2::new(0.0, s)]);
            ring_start.push(points.len() as u32);
            polygon_start.push(ring_start.len() as u32 - 1);
        }

        let polygons = Polygons {
            points: &points,
            ring_start: &ring_start,
            polygon_start: &polygon_start,
        };
        let mut blocks = extrude(&polygons, DVec2::new(0.5, 0.33));
        let before = blocks.indices.clone();
        let chunks = chunk_blocks(&mut blocks);

        assert_eq!(chunks.start.len(), chunks.grid.len() + 1);
        assert_eq!(*chunks.start.last().unwrap() as usize, before.len());
        assert!(chunks.reach > 0.0 && chunks.reach < step);

        let mut a = before.as_chunks::<3>().0.to_vec();
        let mut b = blocks.indices.as_chunks::<3>().0.to_vec();

        a.sort_unstable();
        b.sort_unstable();
        assert_eq!(a, b);

        // West first now (the last polygons), each polygon in its square, its triangles together, in their order
        let feature_of = |i: u32| blocks.vertices[i as usize].feature;

        assert!(feature_of(blocks.indices[0]) >= 38);

        let mut seen = Vec::new();

        for s in 0..chunks.grid.len() {
            let range = chunks.start[s] as usize..chunks.start[s + 1] as usize;
            let mut features: Vec<u32> = blocks.indices[range].iter().map(|&i| feature_of(i)).collect();

            features.dedup();
            assert!(features.is_sorted(), "{features:?}");
            seen.extend(features);
        }
        seen.sort_unstable();
        assert_eq!(seen, (0..40).collect::<Vec<_>>());
    }

    #[test]
    fn walls_count_their_distances_along_their_line_wherever_they_are_cut() {
        // The same building, whole and cut at x = 0.50003 (as a tile's edge cuts it): its south wall (y = 0.33002)
        let blocks = |points: Vec<DVec2>| {
            let ring_start = [0, points.len() as u32];
            let polygon_start = [0, 1];

            extrude(
                &Polygons {
                    points: &points,
                    ring_start: &ring_start,
                    polygon_start: &polygon_start,
                },
                DVec2::new(0.5, 0.33),
            )
        };
        let (x0, x1, cut, y0, y1) = (0.50001, 0.50005, 0.50003, 0.33, 0.33002);
        let whole = blocks(vec![
            DVec2::new(x0, y1),
            DVec2::new(x1, y1),
            DVec2::new(x1, y0),
            DVec2::new(x0, y0),
        ]);
        let part = blocks(vec![
            DVec2::new(cut, y1),
            DVec2::new(x1, y1),
            DVec2::new(x1, y0),
            DVec2::new(cut, y0),
        ]);
        // The along distance of the foot of the south wall at x, its first vertex in each
        let foot = |b: &Blocks, x: f64| {
            b.vertices
                .iter()
                .find(|v| v.level < 0.5 && (f64::from(v.offset[0]) + 0.5 - x).abs() < 1e-9 && v.offset[1] > 0.0)
                .map(|v| f64::from(v.along))
        };
        let (Some(a), Some(c)) = (foot(&whole, x0), foot(&part, cut)) else {
            panic!("no south wall");
        };

        // The roofs at 0; small numbers, the cut wall's start the same distance along its line as on the whole wall
        assert!(
            whole
                .vertices
                .iter()
                .filter(|v| v.shade > 0.95)
                .all(|v| v.along.abs() < f32::EPSILON)
        );
        assert!((0.0..ALONG_STEP).contains(&a));
        assert!(((c - a) - (cut - x0)).abs() < 1e-9, "{a} {c}");
    }

    #[test]
    fn no_wall_rises_along_the_edges_of_the_tile_a_building_is_cut_to() {
        // A building cut at the west edge of its tile (x = 0.5): three walls, not four
        let points = [
            DVec2::new(0.5, 0.33002),
            DVec2::new(0.50004, 0.33002),
            DVec2::new(0.50004, 0.33),
            DVec2::new(0.5, 0.33),
        ];
        let polygons = Polygons {
            points: &points,
            ring_start: &[0, 4],
            polygon_start: &[0, 1],
        };
        let walls = |b: &Blocks| b.vertices.iter().filter(|v| v.shade < 0.95).count() / 4;
        let tile = [DVec2::new(0.5, 0.32), DVec2::new(0.51, 0.34)];

        assert_eq!(walls(&extrude(&polygons, DVec2::ZERO)), 4);
        assert_eq!(
            walls(&extrude_in(&polygons, DVec2::ZERO, Some(tile), Roofs::default())),
            3
        );
    }

    #[test]
    fn blocks_take_their_roofs_flat_where_a_tile_cuts_them() {
        // A square of some 10 m at 48° north, its roof hipped; the same cut by a tile's edge along its west side
        let side = 10.0 / 26_800_000.0;
        let square = |x: f64| {
            vec![
                DVec2::new(x, 0.35),
                DVec2::new(x + side, 0.35),
                DVec2::new(x + side, 0.35 + side),
                DVec2::new(x, 0.35 + side),
            ]
        };
        let blocks = |points: Vec<DVec2>, tile: Option<[DVec2; 2]>, whole: &[DVec2]| {
            let (ring_start, polygon_start) = ([0, points.len() as u32], [0, 1]);
            let polygons = Polygons {
                points: &points,
                ring_start: &ring_start,
                polygon_start: &polygon_start,
            };
            let roofs = Roofs {
                shapes: &[RoofShape::Hipped.number()],
                heights: &[f32::NAN],
                outlines: whole,
                outline_start: &[0, whole.len() as u32],
                metres: 26_800_000.0,
            };

            extrude_in(&polygons, DVec2::new(0.5, 0.35), tile, roofs)
        };
        let is_level = |v: &Block, level: f32| (v.level - level).abs() < 0.5;
        let whole = blocks(square(0.5), None, &[]);
        let roof: Vec<&Block> = whole.vertices.iter().filter(|v| is_level(v, 2.0)).collect();

        // Four slopes of three points, their top at the roof's height (depth 0), their foot on the walls' top
        assert_eq!(roof.len(), 12);
        assert!(roof.iter().any(|v| v.roof[0].abs() < 1e-6) && roof.iter().all(|v| v.roof[1] > 2.0));
        assert!(
            whole
                .vertices
                .iter()
                .filter(|v| is_level(v, 1.0))
                .all(|v| (v.roof[0] - v.roof[1]).abs() < 1e-6)
        );
        // Cut at its west side by a tile: flat, at the building's height
        let tile = [DVec2::new(0.5, 0.0), DVec2::new(1.0, 1.0)];
        let cut = blocks(square(0.5), Some(tile), &[]);

        assert!(cut.vertices.iter().all(|v| v.roof[0].abs() + v.roof[1].abs() < 1e-6));
        assert_eq!(cut.vertices.iter().filter(|v| is_level(v, 2.0)).count(), 4);
        // Its east half in a tile, its whole outline given: the hipped roof over the whole building, cut down the middle
        // (its top on the tile's edge), as high as the whole one
        let middle = 0.5 + side / 2.0;
        let half = vec![
            DVec2::new(middle, 0.35),
            DVec2::new(0.5 + side, 0.35),
            DVec2::new(0.5 + side, 0.35 + side),
            DVec2::new(middle, 0.35 + side),
        ];
        let east = blocks(
            half,
            Some([DVec2::new(middle, 0.0), DVec2::new(1.0, 1.0)]),
            &square(0.5),
        );
        let peak = |b: &Blocks| b.vertices.iter().map(|v| v.roof[1]).fold(0.0, f32::max);

        assert!((peak(&east) - peak(&whole)).abs() < 1e-3);
        assert!(
            east.vertices
                .iter()
                .filter(|v| is_level(v, 2.0))
                .all(|v| f64::from(v.offset[0]) >= side / 2.0 - 1e-9)
        );
        assert!(east.vertices.iter().any(|v| is_level(v, 2.0) && v.roof[0].abs() < 1e-3));
        // Both on the relief at one height, that of the whole building's middle
        assert_eq!(east.vertices[0].centroid, whole.vertices[0].centroid);
    }

    #[test]
    fn overlapping_polygons_make_one_part() {
        // 10,000 polygons each claiming all 10,000 rings: each ring goes to one polygon only
        let points = [DVec2::ZERO, DVec2::X * 1e-6, DVec2::ONE * 1e-6];
        let ring_start: Vec<u32> = (0..=10_000).map(|_| 0).chain([3]).collect();
        let polygon_start: Vec<u32> = (0..=10_000).map(|p| if p % 2 == 0 { 0 } else { u32::MAX }).collect();
        let polygons = Polygons {
            points: &points,
            ring_start: &ring_start,
            polygon_start: &polygon_start,
        };

        assert_eq!(extrude(&polygons, DVec2::ZERO).parts.len(), 1);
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
            let _ = extrude(&polygons, DVec2::ZERO);
        }
    }

    #[test]
    fn offsets_running_backwards_read_each_point_once() {
        // One square, its ring claimed again and again as holes (as the fuzzer's slow input): the square alone
        let points = [
            DVec2::new(0.5, 0.33),
            DVec2::new(0.5001, 0.33),
            DVec2::new(0.5001, 0.3301),
            DVec2::new(0.5, 0.3301),
        ];
        let polygons = Polygons {
            points: &points,
            ring_start: &[0, 4, 0, 4, 1, 4, 0, 4],
            polygon_start: &[0, 7],
        };
        let once = Polygons {
            points: &points,
            ring_start: &[0, 4],
            polygon_start: &[0, 1],
        };

        assert_eq!(
            extrude(&polygons, points[0]).indices.len(),
            extrude(&once, points[0]).indices.len()
        );
    }
}
