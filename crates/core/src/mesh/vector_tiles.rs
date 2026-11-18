//! The geometry of a vector tile made ready for the GPU, without WebGL: its fills triangulated sublayer by sublayer
//! (each style layer's polygons one after the other, cut along the grid, with their prisms over the relief), its lines
//! cut into pieces around the tile's center, the polygons of its raised sublayers (a style's `fill-extrusion` layers)
//! extruded into blocks around the same center. The engine runs it on the main thread when it is given the geometry
//! alone; the tessellation module (`isard_tess_bg.wasm`) runs the same code in the basemap workers, so that the main
//! thread only uploads what comes out.

use crate::mesh::pieces::{self, Lines, Piece};
use crate::mesh::shapes::{self, Block, Polygons, Vertex};
use glam::DVec2;
use std::ops::Range;

/// Mercator points of interleaved coordinates, and the bounds of those that are numbers: the anchors' own
pub use crate::view::anchor::{bounds, points};

/// Polylines in Mercator: line `l` has the points `start[l] .. start[l + 1]` of `points` and belongs to `feature[l]`
pub struct Polylines<'a> {
    /// Interleaved x, y
    pub points: &'a [f64],
    /// Points of line `l`: `start[l] .. start[l + 1]` (counted in points)
    pub start: &'a [u32],
    /// Feature of each line
    pub feature: &'a [u32],
}

/// A piece of a tile's line as uploaded (36 bytes): the piece, then the direction its line comes from at its start
/// and the one it goes on in at its end (`pieces::build_bent`), which its joins and offset are drawn with
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct TilePiece {
    /// The piece
    pub piece: Piece,
    /// Diamond angles in Mercator (`pieces::diamond`, y towards the south)
    pub bends: [f32; 2],
}

/// The parts a bucket of a tile's line pieces allows at most over the relief, in order (`sorted_by_parts`)
pub const BUCKETS: [u32; 4] = [1, 2, 4, 8];

/// Per sublayer, each bucket's pieces (first, count)
pub type Buckets = Vec<[(u32, u32); 4]>;

/// The bucket of a piece of `parts` parts: the first that allows them
fn bucket_of(parts: u32) -> usize {
    BUCKETS.iter().position(|&b| parts <= b).unwrap_or(BUCKETS.len() - 1)
}

/// A tile's line pieces laid out by bucket within each sublayer's range (`ranges`: first, end), each bucket in its
/// pieces' order; `parts` the parts each piece is drawn in over the relief (missing: the most). The pieces, and each
/// sublayer's buckets: each bucket drawn with the vertices of its parts alone
#[must_use]
pub fn sorted_by_parts(pieces: &[TilePiece], parts: &[u32], ranges: &[(u32, u32)]) -> (Vec<TilePiece>, Buckets) {
    let mut out = pieces.to_vec();
    let mut buckets = Vec::with_capacity(ranges.len());

    for &(first, end) in ranges {
        let (first, end) = (first as usize, (end as usize).min(pieces.len()));
        let mut table = [(first as u32, 0u32); 4];

        if first < end {
            let mut by_bucket: [Vec<TilePiece>; 4] = Default::default();

            for (k, piece) in pieces[first..end].iter().enumerate() {
                let p = parts.get(first + k).copied().unwrap_or(BUCKETS[3]);

                by_bucket[bucket_of(p)].push(*piece);
            }

            let mut at = first;

            for (b, list) in by_bucket.iter().enumerate() {
                table[b] = (at as u32, list.len() as u32);
                out[at..at + list.len()].copy_from_slice(list);
                at += list.len();
            }
        }
        buckets.push(table);
    }

    (out, buckets)
}

/// Fill geometry of a tile: the polygons of every sublayer, one after the other
pub struct TileFills<'a> {
    /// The polygons, Mercator 0-1
    pub polygons: Polygons<'a>,
    /// Feature of each polygon (in the tile's table)
    pub feature: &'a [u32],
    /// First polygon of each sublayer, and the end
    pub start: &'a [u32],
    /// Per sublayer: whether its polygons are raised into blocks (non-zero) rather than filled; missing: filled
    pub raised: &'a [u8],
    /// The tile's corners (Mercator) its polygons are cut to: no wall of a block along its edges
    pub tile: Option<[DVec2; 2]>,
    /// The roofs of its blocks, per polygon (`shapes::Roofs`; none: flat)
    pub roofs: shapes::Roofs<'a>,
}

/// Line geometry of a tile: the polylines of every sublayer, one after the other
pub struct TileLines<'a> {
    /// The polylines, Mercator 0-1, each with its feature
    pub lines: Polylines<'a>,
    /// First line of each sublayer, and the end
    pub start: &'a [u32],
}

/// A tile ready for the GPU: the vertices and triangles of its fills, the pieces and line table of its lines, the
/// ranges of each sublayer in them, and the extent of the whole (its center is the origin of the pieces)
#[derive(Debug, Default, PartialEq)]
pub struct TileMesh {
    /// Fill vertices, each with its feature (not its polygon)
    pub vertices: Vec<Vertex>,
    /// Fill triangles
    pub indices: Vec<u32>,
    /// Per sublayer: its top cap, then the rest of its prism (indices: first, end)
    pub fill_ranges: Vec<[(u32, u32); 2]>,
    /// Whether the prisms were built (the fills drawn over the relief)
    pub prism: bool,
    /// Line pieces with their bends, sublayer after sublayer
    pub pieces: Vec<TilePiece>,
    /// Feature and length of each line, two floats each
    pub line_table: Vec<f32>,
    /// Per sublayer: its pieces (first, end)
    pub line_ranges: Vec<(u32, u32)>,
    /// The blocks of the raised sublayers (`shapes::Block`, around the center of the extent, each with its feature)
    pub blocks: Vec<Block>,
    /// Their triangles
    pub block_indices: Vec<u32>,
    /// Per sublayer: its blocks' indices (first, end)
    pub block_ranges: Vec<(u32, u32)>,
    /// Lower corner of the fills' and lines' points (zero without any)
    pub min: DVec2,
    /// Upper corner
    pub max: DVec2,
}

impl TileMesh {
    /// The origin of the line pieces: the center of the extent
    #[must_use]
    pub fn origin(&self) -> DVec2 {
        (self.min + self.max) / 2.0
    }
}

/// The parts of a sequence of `start` (first item of each part, and the end) as ranges, clamped to `len` items and
/// never running backwards
#[must_use]
pub fn parts(start: &[u32], len: usize) -> Vec<Range<usize>> {
    let mut end = 0;

    start
        .windows(2)
        .map(|w| {
            let first = (w[0] as usize).min(len).max(end);
            let last = (w[1] as usize).min(len).max(first);

            end = last;

            first..last
        })
        .collect()
}

/// The pieces of polylines (`pieces`) around `origin`, `points` already read from `geometry.points`, and the table of
/// their lines (feature and length of each). Each line is an edge from its first point to its last, along its
/// points; `start` and `feature` as they come from the page, whatever their lengths and values
#[must_use]
pub fn build_lines(geometry: &Polylines, points: &[DVec2], origin: DVec2) -> (pieces::Pieces, Vec<f32>) {
    let (built, _, table) = lines_of(geometry, points, origin, false);

    (built, table)
}

/// The points of line `l` of `geometry` (`points` read from its coordinates), and where they start: none where its
/// bounds are off
fn line_points<'a>(geometry: &Polylines, points: &'a [DVec2], l: usize) -> (usize, &'a [DVec2]) {
    let end = (geometry.start[l + 1] as usize).min(points.len());
    let first = (geometry.start[l] as usize).min(end);

    (first, &points[first..end])
}

/// `build_lines`, and the bends of the pieces if `bent` (`pieces::build_bent`; empty otherwise)
fn lines_of(
    geometry: &Polylines,
    points: &[DVec2],
    origin: DVec2,
    bent: bool,
) -> (pieces::Pieces, Vec<[f32; 2]>, Vec<f32>) {
    let count = geometry.start.len().saturating_sub(1).min(geometry.feature.len());
    let mut nodes = Vec::with_capacity(count * 2);
    let mut edges = Vec::with_capacity(count * 2);
    let mut table = Vec::with_capacity(count * 2);

    for l in 0..count {
        let (_, line) = line_points(geometry, points, l);
        let (a, b) = match line {
            [a, .., b] => (*a, *b),
            [a] => (*a, *a),
            [] => (DVec2::ZERO, DVec2::ZERO),
        };

        edges.extend([nodes.len() as u32, nodes.len() as u32 + 1]);
        nodes.extend([a, b]);

        let length: f64 = line.windows(2).map(|w| w[0].distance(w[1])).sum();

        table.extend([geometry.feature[l] as f32, length as f32]);
    }

    let lines = Lines {
        // No line: no entry either (`start` may be empty)
        start: geometry.start.get(..=count).unwrap_or_default(),
        points,
    };

    if bent {
        let (built, bends) = pieces::build_bent(&nodes, &edges, Some(&lines), origin);

        (built, bends, table)
    } else {
        (pieces::build(&nodes, &edges, Some(&lines), origin), Vec::new(), table)
    }
}

/// The heights of each piece's ends (`build_lines`'s pieces of `geometry`), metres: the height of its line at the
/// fraction of its length there, between the heights of the points around it (`heights`, one per point of
/// `geometry.points`, 0 where missing). Lines in space: a measure from a roof to the street, a flight path
#[must_use]
pub fn piece_heights(geometry: &Polylines, points: &[DVec2], built: &[Piece], heights: &[f64]) -> Vec<[f32; 2]> {
    let count = geometry.start.len().saturating_sub(1).min(geometry.feature.len());
    // Each line's points and its points' distances from its first, by line (edge)
    let lines: Vec<(usize, Vec<f64>)> = (0..count)
        .map(|l| {
            let (first, line) = line_points(geometry, points, l);
            let along = std::iter::once(0.0)
                .chain(line.windows(2).scan(0.0, |d, w| {
                    *d += w[0].distance(w[1]);

                    Some(*d)
                }))
                .collect();

            (first, along)
        })
        .collect();
    let height_at = |edge: u32, fraction: f32| -> f32 {
        let Some((first, along)) = lines.get(edge as usize) else {
            return 0.0;
        };
        let h = |i: usize| heights.get(first + i).copied().unwrap_or(0.0);
        let total = along.last().copied().unwrap_or(0.0);
        let distance = f64::from(fraction.clamp(0.0, 1.0)) * total;
        // The segment holding that distance: its last point not past it
        let i = along.partition_point(|&a| a <= distance).saturating_sub(1);

        match (along.get(i), along.get(i + 1)) {
            (Some(&a), Some(&b)) if b > a => (h(i) + (h(i + 1) - h(i)) * (distance - a) / (b - a)) as f32,
            _ => h(i) as f32,
        }
    };

    built
        .iter()
        .map(|p| [height_at(p.edge, p.fractions[0]), height_at(p.edge, p.fractions[1])])
        .collect()
}

/// A line layer's pieces (`pieces`), the table of their lines (feature and length of each), their origin, and the
/// heights of the pieces' ends if the points have some (`heights`, one per point; empty: on the ground). Each line is an
/// edge from its first point to its last, along its points; `start` and `feature` as they come from the page, whatever
/// their lengths and values
#[must_use]
pub fn line_layer(geometry: &Polylines, heights: &[f64]) -> (pieces::Pieces, Vec<f32>, DVec2, Option<Vec<[f32; 2]>>) {
    let points = points(geometry.points);
    let origin = bounds(&points).map_or(DVec2::ZERO, |(min, max)| (min + max) / 2.0);
    let (built, table) = build_lines(geometry, &points, origin);
    let lifted = (!heights.is_empty()).then(|| piece_heights(geometry, &points, &built.pieces, heights));

    (built, table, origin, lifted)
}

/// The pieces of the lines of every sublayer around `origin`, one sublayer after the other: the pieces with their
/// bends, the line table (feature and length of each line) and the pieces of each sublayer
#[must_use]
pub fn line_mesh(geometry: &TileLines, origin: DVec2) -> (Vec<TilePiece>, Vec<f32>, Vec<(u32, u32)>) {
    let points = points(geometry.lines.points);
    let count = geometry
        .lines
        .start
        .len()
        .saturating_sub(1)
        .min(geometry.lines.feature.len());
    let mut all = Vec::new();
    let mut table = Vec::new();
    let mut ranges = Vec::new();

    for part in parts(geometry.start, count) {
        let sub = Polylines {
            points: geometry.lines.points,
            start: geometry.lines.start.get(part.start..=part.end).unwrap_or_default(),
            feature: &geometry.lines.feature[part.clone()],
        };
        let (built, bends, sub_table) = lines_of(&sub, &points, origin, true);
        // The pieces point at the lines of the sublayer: past those of the sublayers before in the table
        let offset = (table.len() / 2) as u32;
        let first = all.len() as u32;

        all.extend(built.pieces.iter().zip(&bends).map(|(p, &bends)| TilePiece {
            piece: Piece {
                edge: p.edge + offset,
                ..*p
            },
            bends,
        }));
        table.extend(sub_table);
        ranges.push((first, all.len() as u32));
    }

    (all, table, ranges)
}

/// The fills of a tile for the GPU: the vertices, the triangles, and per sublayer its top cap and the rest of its prism
/// (indices: first, end)
pub type FillMesh = (Vec<Vertex>, Vec<u32>, Vec<[(u32, u32); 2]>);

/// The polygons of a sublayer (`part`: their numbers), their offsets into every ring and point
fn sublayer_polygons<'a>(polygons: &Polygons<'a>, part: &Range<usize>) -> Polygons<'a> {
    Polygons {
        points: polygons.points,
        ring_start: polygons.ring_start,
        polygon_start: polygons.polygon_start.get(part.start..=part.end).unwrap_or_default(),
    }
}

/// The feature of a sublayer's polygon (`polygon`: its number in the sublayer `part`), `u32::MAX` if it has none
fn feature_of(polygon_feature: &[u32], part: &Range<usize>, polygon: u32) -> u32 {
    polygon_feature
        .get(part.start + polygon as usize)
        .copied()
        .unwrap_or(u32::MAX)
}

/// The polygons triangulated sublayer by sublayer (`parts`: the polygons of each; those `raised` left out), with their
/// prisms if `prism`: the vertices (each with the feature of its polygon, `polygon_feature`), the triangles, and per
/// sublayer its top cap and the rest of its prism
#[must_use]
pub fn fill_mesh(
    polygons: &Polygons,
    polygon_feature: &[u32],
    parts: &[Range<usize>],
    raised: &[u8],
    prism: bool,
) -> FillMesh {
    let mut vertices: Vec<Vertex> = Vec::new();
    let mut indices: Vec<u32> = Vec::new();
    let mut ranges = Vec::with_capacity(parts.len());

    for (s, part) in parts.iter().enumerate() {
        // A raised sublayer has blocks, not fills
        if raised.get(s).is_some_and(|&r| r != 0) {
            let at = indices.len() as u32;

            ranges.push([(at, at), (at, at)]);
            continue;
        }

        let mesh = shapes::triangulate_with(&sublayer_polygons(polygons, part), shapes::SQUARE, prism);
        let base = vertices.len() as u32;
        let first = indices.len() as u32;

        // Polygon numbers of the sublayer to features
        vertices.extend(mesh.vertices.iter().map(|v| Vertex {
            feature: feature_of(polygon_feature, part, v.feature),
            ..*v
        }));
        indices.extend(mesh.indices.iter().map(|i| i + base));

        let top = first + mesh.top as u32;

        ranges.push([(first, top), (top, indices.len() as u32)]);
    }

    (vertices, indices, ranges)
}

/// The blocks of a tile: the polygons of its raised sublayers (`raised`) extruded around `origin` with their `roofs`
/// (per polygon), sublayer by sublayer, each vertex with the feature of its polygon (`polygon_feature`): the
/// vertices, the triangles, and per sublayer its triangles (first, end; empty for the others)
#[must_use]
pub fn block_mesh(
    polygons: &Polygons,
    polygon_feature: &[u32],
    parts: &[Range<usize>],
    raised: &[u8],
    origin: DVec2,
    tile: Option<[DVec2; 2]>,
    roofs: shapes::Roofs,
) -> (Vec<Block>, Vec<u32>, Vec<(u32, u32)>) {
    // The sublayers extruded one after the other into the same arrays: a tile of a dense city holds tens of megabytes
    // of blocks, not copied from a sublayer's arrays into the tile's
    let mut out = shapes::Blocks::default();
    let mut ranges = Vec::with_capacity(parts.len());

    for (s, part) in parts.iter().enumerate() {
        let first = out.indices.len() as u32;

        if raised.get(s).is_some_and(|&r| r != 0) {
            // The roofs of the sublayer's polygons
            let roofs = shapes::Roofs {
                shapes: roofs.shapes.get(part.clone()).unwrap_or_default(),
                heights: roofs.heights.get(part.clone()).unwrap_or_default(),
                // Where its outlines start (in the tile's whole list)
                outline_start: roofs.outline_start.get(part.start..=part.end).unwrap_or_default(),
                ..roofs
            };
            let base = out.vertices.len();

            shapes::extrude_into(&mut out, &sublayer_polygons(polygons, part), origin, tile, roofs);

            // Polygon numbers of the sublayer to features
            for v in &mut out.vertices[base..] {
                v.feature = feature_of(polygon_feature, part, v.feature);
            }
        }
        ranges.push((first, out.indices.len() as u32));
    }

    (out.vertices, out.indices, ranges)
}

/// A tile's corners as the page gives them (west, north, east, south, Mercator), None for anything else
#[must_use]
pub fn tile_corners(numbers: &[f64]) -> Option<[DVec2; 2]> {
    match *numbers {
        [w, n, e, s] => Some([DVec2::new(w, n), DVec2::new(e, s)]),
        _ => None,
    }
}

/// A tile made ready for the GPU (see the module): its fills triangulated, with their prisms if `prism`, its lines cut
/// into pieces around the center of everything
#[must_use]
pub fn tessellate(fills: &TileFills, lines: &TileLines, prism: bool) -> TileMesh {
    let line_points = points(lines.lines.points);
    let extent = [bounds(fills.polygons.points), bounds(&line_points)]
        .into_iter()
        .flatten()
        .reduce(|(a, b), (c, d)| (a.min(c), b.max(d)));
    let (min, max) = extent.unwrap_or((DVec2::ZERO, DVec2::ZERO));
    let (pieces, line_table, line_ranges) = line_mesh(lines, (min + max) / 2.0);
    let polygon_count = fills.polygons.polygon_start.len().saturating_sub(1);
    let fill_parts = parts(fills.start, polygon_count);
    let (vertices, indices, fill_ranges) = fill_mesh(&fills.polygons, fills.feature, &fill_parts, fills.raised, prism);
    let (blocks, block_indices, block_ranges) = block_mesh(
        &fills.polygons,
        fills.feature,
        &fill_parts,
        fills.raised,
        (min + max) / 2.0,
        fills.tile,
        fills.roofs,
    );

    TileMesh {
        vertices,
        indices,
        fill_ranges,
        prism,
        pieces,
        line_table,
        line_ranges,
        blocks,
        block_indices,
        block_ranges,
        min,
        max,
    }
}

#[cfg(test)]
mod tests;
