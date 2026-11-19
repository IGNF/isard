//! Extruded polygons (buildings): a roof per polygon (flat, or of a shape: `roofs`) and a shaded wall along every
//! edge, then the blocks sorted by square of their centroids (`chunk_blocks`).

mod roofs;
#[cfg(test)]
mod tests;

pub use roofs::RoofShape;

use crate::mesh::pieces::{Grid, sort_by_square};
use crate::mesh::shapes::{Polygons, area, polygon_rings};
use glam::DVec2;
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

/// A polygon's roof generated from its outline (`Roofs::shapes`)
pub const GENERATED_ROOF: u8 = 255;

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
        let centroid = outer.iter().sum::<DVec2>() / outer.len() as f64;
        let radius = outer.iter().map(|q| q.distance(centroid)).fold(0.0, f64::max);
        // The whole building's outline: its roof built over it then cut to the tile; a building cut without it keeps a
        // flat roof (its ridges would stop at the tile's edge), as one with a courtyard
        let whole = roofs.outline(p);
        let cut = whole.is_none() && tile.is_some_and(|t| outer.iter().any(|&q| on_tile_edge(q, t)));
        let sloped = if rings.len() == 1 && !cut {
            roofs.sloped(p, whole.unwrap_or(outer))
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

            out.vertices.extend(all.iter().map(|&m| vertex(m, 2.0, 1.0, 0.0)));
            out.indices.extend(triangles.iter().map(|&i| start + i));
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
        push_face(out, &cut_to(face), |q| face_vertex(q, 2.0, roof_shade(face)));
    }
    for gable in &roof.gables {
        let light = wall_shade(DVec2::new(gable.normal.x, gable.normal.y));

        push_face(out, &cut_to(gable), |q| face_vertex(q, 3.0, light));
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

/// The light on a wall facing `normal` (horizontal, unit): 0.72 to 0.92, the brightest facing the light
fn wall_shade(normal: DVec2) -> f32 {
    (0.72 + 0.2 * normal.dot(LIGHT).max(0.0)) as f32
}

/// The light on a roof's face: 1 on a flat one, a slope a little brighter facing the light than away from it
fn roof_shade(face: &RoofFace) -> f32 {
    let n = face.normal;

    (0.8 + 0.2 * n.z + 0.15 * DVec2::new(n.x, n.y).dot(LIGHT)).clamp(0.6, 1.0) as f32
}

/// A convex face (its points with their depth under the roof's top) as a fan of triangles, `vertex` making each of
/// its points' vertices
fn push_face(out: &mut Blocks, points: &[(DVec2, f64)], vertex: impl Fn((DVec2, f64)) -> Block) {
    let first = out.vertices.len() as u32;
    let last = points.len().saturating_sub(1) as u32;

    out.vertices.extend(points.iter().map(|&q| vertex(q)));
    out.indices
        .extend((1..last).flat_map(|k| [first, first + k, first + k + 1]));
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
            out.indices.extend([s, s + 1, s + 2, s, s + 2, s + 3]);
        }
    }
}

/// Squares of the culling grid of extruded blocks along the longer side of their extent
const BLOCK_SQUARES_ACROSS: f64 = 32.0;
/// Smallest square of that grid, Mercator (about 100 m at the equator)
const MIN_BLOCK_SQUARE: f64 = 100.0 / 40_075_016.686;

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
