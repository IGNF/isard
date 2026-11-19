//! The geometry of a vector tile made ready for the GPU, without WebGL: its fills triangulated sublayer by sublayer
//! (each style layer's polygons one after the other, cut along the grid, with their prisms over the relief), its lines
//! cut into pieces around the tile's center, the polygons of its raised sublayers (a style's `fill-extrusion` layers)
//! extruded into blocks around the same center. The engine runs it on the main thread when it is given the geometry
//! alone; the tessellation module (`isard_tess_bg.wasm`) runs the same code in the basemap workers, so that the main
//! thread only uploads what comes out.

use crate::city::extrusion::{self, Block};
use crate::mesh::pieces::{self, BUCKETS, Lines, Piece};
use crate::mesh::shapes::{self, Polygons, Vertex};
use crate::view::camera::mercator;
use glam::DVec2;
use std::ops::Range;

/// Mercator points of interleaved coordinates, and the bounds of those that are numbers: the anchors' own
pub use crate::view::anchor::{bounds, points};

pub mod cut;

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
    /// The roofs of its blocks, per polygon (`extrusion::Roofs`; none: flat)
    pub roofs: extrusion::Roofs<'a>,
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
    /// The blocks of the raised sublayers (`extrusion::Block`, around the center of the extent, each with its feature)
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
    roofs: extrusion::Roofs,
) -> (Vec<Block>, Vec<u32>, Vec<(u32, u32)>) {
    // The sublayers extruded one after the other into the same arrays: a tile of a dense city holds tens of megabytes
    // of blocks, not copied from a sublayer's arrays into the tile's
    let mut out = extrusion::Blocks::default();
    let mut ranges = Vec::with_capacity(parts.len());

    for (s, part) in parts.iter().enumerate() {
        let first = out.indices.len() as u32;

        if raised.get(s).is_some_and(|&r| r != 0) {
            // The roofs of the sublayer's polygons
            let roofs = extrusion::Roofs {
                shapes: roofs.shapes.get(part.clone()).unwrap_or_default(),
                heights: roofs.heights.get(part.clone()).unwrap_or_default(),
                // Where its outlines start (in the tile's whole list)
                outline_start: roofs.outline_start.get(part.start..=part.end).unwrap_or_default(),
                ..roofs
            };
            let base = out.vertices.len();

            extrusion::extrude_into(&mut out, &sublayer_polygons(polygons, part), origin, tile, roofs);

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

/// The tiles of level `z` in view, within a window around `center` (Mercator; a tilted view's bounds reach far), the
/// `max_tiles` nearest to the center first, as column and row (the SDK's `tilesAround`). `bounds` are the view's
/// (west, south, east, north, degrees); across the antimeridian the window's columns go on round the world, each tile
/// once
#[must_use]
pub fn tiles_around(z: u8, center: DVec2, bounds: [f64; 4], max_tiles: usize) -> Vec<(u32, u32)> {
    let n = f64::from(1u32 << z.min(30));
    let [west, south, east, north] = bounds;
    let tile = |lon: f64, lat: f64| (mercator(lon, lat) * n).floor();
    let (north_west, south_east) = (tile(west, north), tile(east, south));
    let c = center * n;
    let reach = (max_tiles as f64).sqrt().ceil() + 2.0;
    let (left, right) = (c.x.floor() - reach, c.x.floor() + reach);
    let (x0, x1) = if left < 0.0 || right > n - 1.0 {
        (left, right)
    } else {
        (left.max(north_west.x), right.min(south_east.x))
    };
    let (y0, y1) = (
        north_west.y.max(0.0).max(c.y.floor() - reach),
        south_east.y.min(n - 1.0).min(c.y.floor() + reach),
    );
    let mut wanted: Vec<(f64, f64)> = (y0 as i64..=y1 as i64)
        .flat_map(|y| (x0 as i64..=x1 as i64).map(move |x| (x as f64, y as f64)))
        .collect();
    let distance = |&(x, y): &(f64, f64)| (DVec2::new(x, y) + 0.5 - c).length();

    wanted.sort_by(|a, b| distance(a).total_cmp(&distance(b)));

    let mut seen = std::collections::HashSet::new();

    wanted
        .into_iter()
        .map(|(x, y)| (x.rem_euclid(n) as u32, y as u32))
        .filter(|tile| seen.insert(*tile))
        .take(max_tiles)
        .collect()
}

#[cfg(test)]
mod tests {
    /// A piece told by its first coordinate
    fn piece_at(x: f32) -> TilePiece {
        TilePiece {
            piece: crate::mesh::pieces::Piece {
                from: [x, 0.0],
                to: [x, 1.0],
                fractions: [0.0, 1.0],
                edge: 0,
            },
            bends: [0.0; 2],
        }
    }

    #[test]
    fn each_sublayers_pieces_are_laid_out_by_bucket_in_their_order() {
        let pieces: Vec<TilePiece> = (0..7).map(|i| piece_at(i as f32)).collect();
        // Sublayer 0: pieces 0 to 3; sublayer 1: 4 to 6
        let parts = [1, 5, 1, 2, 3, 1, 8];
        let (out, buckets) = sorted_by_parts(&pieces, &parts, &[(0, 4), (4, 7)]);
        let order: Vec<f32> = out.iter().map(|p| p.piece.from[0]).collect();

        assert_eq!(order, vec![0.0, 2.0, 3.0, 1.0, 5.0, 4.0, 6.0]);
        assert_eq!(buckets[0], [(0, 2), (2, 1), (3, 0), (3, 1)]);
        assert_eq!(buckets[1], [(4, 1), (5, 0), (5, 1), (6, 1)]);
    }

    use super::*;
    use crate::city::extrusion;

    #[test]
    fn malformed_lines_do_not_panic() {
        let points = [0.5, 0.5, 0.5001, 0.5, 0.5001, 0.5001, f64::INFINITY, 0.5];

        for (start, feature) in [
            (&[][..], &[][..]),
            (&[], &[1, 2]),
            (&[0], &[0]),
            (&[0, 3], &[]),
            (&[0, u32::MAX], &[0]),
            (&[u32::MAX, 0, 3], &[0, 1]),
            (&[3, 1, 4], &[0, 1]),
        ] {
            // With heights too: malformed starts read none past the points
            let (built, table, origin, heights) = line_layer(
                &Polylines {
                    points: &points,
                    start,
                    feature,
                },
                &[1.0, 2.0, 3.0],
            );

            assert_eq!(heights.map(|h| h.len()), Some(built.pieces.len()), "{start:?}");
            let lines = start.len().saturating_sub(1).min(feature.len());

            assert_eq!(table.len(), lines * 2, "{start:?}");
            assert!(origin.is_finite());
            assert!(
                built
                    .pieces
                    .iter()
                    .all(|q| q.from.iter().chain(&q.to).all(|v| v.is_finite()))
            );
            assert_eq!(built.start.len(), built.grid.len() + 1);
        }

        // A good line: its pieces, its feature and length
        let (built, table, _, heights) = line_layer(
            &Polylines {
                points: &points,
                start: &[0, 3],
                feature: &[7],
            },
            &[],
        );

        // No heights: on the ground
        assert!(heights.is_none());

        assert_ne!(built.pieces.len(), 0);
        assert_eq!(table[0], 7.0);
        assert!((f64::from(table[1]) - 0.0002).abs() < 1e-9);
    }

    #[test]
    fn pieces_take_the_heights_of_their_lines_along_them() {
        // A line from a roof at 60 m down to the street at 0, then along it at 0, cut by the grid into pieces: each
        // piece's ends at the height of the line where they lie
        let points = [0.5, 0.33, 0.5001, 0.33, 0.5002, 0.33];
        let geometry = Polylines {
            points: &points,
            start: &[0, 3],
            feature: &[0],
        };
        let mercator = super::points(&points);
        let (built, _) = build_lines(&geometry, &mercator, DVec2::new(0.5001, 0.33));
        let heights = piece_heights(&geometry, &mercator, &built.pieces, &[60.0, 0.0, 0.0]);

        assert_eq!(heights.len(), built.pieces.len());
        for (p, [h0, h1]) in built.pieces.iter().zip(&heights) {
            let expected = |f: f32| if f < 0.5 { 60.0 * (1.0 - 2.0 * f) } else { 0.0 };

            assert!(
                (h0 - expected(p.fractions[0])).abs() < 1e-3,
                "{h0} at {}",
                p.fractions[0]
            );
            assert!(
                (h1 - expected(p.fractions[1])).abs() < 1e-3,
                "{h1} at {}",
                p.fractions[1]
            );
        }
        // Heights missing: 0
        assert!(
            piece_heights(&geometry, &mercator, &built.pieces, &[])
                .iter()
                .all(|h| *h == [0.0, 0.0])
        );
    }

    #[test]
    fn parts_are_clamped_and_never_run_backwards() {
        assert_eq!(parts(&[0, 2, 5], 5), vec![0..2, 2..5]);
        // Past the items, backwards, empty: clamped
        assert_eq!(parts(&[0, 9, 3, 3], 4), vec![0..4, 4..4, 4..4]);
        assert_eq!(parts(&[], 3), Vec::<Range<usize>>::new());
        assert_eq!(parts(&[0], 3), Vec::<Range<usize>>::new());
    }

    #[test]
    fn lines_are_built_sublayer_by_sublayer() {
        // Two sublayers: one line, then two
        let points = [0.5, 0.5, 0.5001, 0.5, 0.5, 0.5, 0.5, 0.5001, 0.5, 0.5, 0.5001, 0.5001];
        let geometry = TileLines {
            lines: Polylines {
                points: &points,
                start: &[0, 2, 4, 6],
                feature: &[0, 1, 2],
            },
            start: &[0, 1, 3],
        };
        let (all, table, ranges) = line_mesh(&geometry, DVec2::splat(0.5));

        assert_eq!(table.len(), 6);
        assert_eq!(&table[..1], &[0.0]);
        assert_eq!((table[2], table[4]), (1.0, 2.0));
        assert_eq!(ranges.len(), 2);
        assert_eq!(ranges[0].0, 0);
        assert_eq!(ranges[0].1, ranges[1].0);
        assert_eq!(ranges[1].1 as usize, all.len());
        // The pieces of the second sublayer point at its lines, after the first one's
        for p in &all[ranges[0].0 as usize..ranges[0].1 as usize] {
            assert_eq!(p.piece.edge, 0);
        }
        for p in &all[ranges[1].0 as usize..ranges[1].1 as usize] {
            assert!(p.piece.edge == 1 || p.piece.edge == 2, "{}", p.piece.edge);
        }
    }

    #[test]
    fn malformed_tile_lines_do_not_panic() {
        let points = [0.5, 0.5, 0.6, 0.5];

        for (start, feature, sublayers) in [
            (&[][..], &[][..], &[][..]),
            (&[0, 2], &[0], &[0, 5]),
            (&[0, u32::MAX], &[0], &[0, 1]),
            (&[0, 2], &[], &[0, 1]),
        ] {
            let geometry = TileLines {
                lines: Polylines {
                    points: &points,
                    start,
                    feature,
                },
                start: sublayers,
            };
            let (_, table, ranges) = line_mesh(&geometry, DVec2::splat(0.5));

            assert_eq!(ranges.len(), sublayers.len().saturating_sub(1));
            assert!(table.len() <= 2);
        }
    }

    #[test]
    fn a_tile_is_tessellated_sublayer_by_sublayer_with_the_features_of_its_polygons() {
        // Two sublayers of one square each, features 7 and 9; one line in the second
        let square = |x: f64| {
            [
                DVec2::new(x, 0.5),
                DVec2::new(x + 0.001, 0.5),
                DVec2::new(x + 0.001, 0.501),
                DVec2::new(x, 0.501),
            ]
        };
        let polygon_points: Vec<DVec2> = square(0.5).into_iter().chain(square(0.502)).collect();
        let fills = TileFills {
            polygons: Polygons {
                points: &polygon_points,
                ring_start: &[0, 4, 8],
                polygon_start: &[0, 1, 2],
            },
            feature: &[7, 9],
            start: &[0, 1, 2],
            raised: &[],
            tile: None,
            roofs: extrusion::Roofs::default(),
        };
        let line_points = [0.5, 0.5, 0.503, 0.501];
        let lines = TileLines {
            lines: Polylines {
                points: &line_points,
                start: &[0, 2],
                feature: &[3],
            },
            start: &[0, 0, 1],
        };
        let flat = tessellate(&fills, &lines, false);
        let prism = tessellate(&fills, &lines, true);

        assert_eq!(flat.fill_ranges.len(), 2);
        // Flat: the top caps only; two triangles a square
        assert!(
            flat.fill_ranges
                .iter()
                .all(|[top, rest]| top.1 - top.0 == 6 && rest.0 == rest.1)
        );
        assert_eq!(flat.indices.len(), 12);
        // The vertices carry the features
        let features: Vec<u32> = flat.vertices.iter().map(|v| v.feature).collect();

        assert!(features.contains(&7) && features.contains(&9));
        assert!(features.iter().all(|f| *f == 7 || *f == 9));
        // With the prisms: more after each top cap, the same top caps
        assert!(prism.fill_ranges.iter().all(|[_, rest]| rest.1 > rest.0));
        assert_eq!(prism.fill_ranges[0][0].1 - prism.fill_ranges[0][0].0, 6);
        // The line in the second sublayer, around the center of everything
        assert_eq!(flat.line_ranges[0].0, flat.line_ranges[0].1);
        assert!(flat.line_ranges[1].1 > flat.line_ranges[1].0);
        assert_eq!(
            flat.line_table,
            vec![3.0, (DVec2::new(0.503, 0.501) - DVec2::splat(0.5)).length() as f32]
        );
        assert_eq!(flat.min, DVec2::new(0.5, 0.5));
        assert_eq!(flat.max, DVec2::new(0.503, 0.501));
        assert!((flat.origin() - DVec2::new(0.5015, 0.5005)).length() < 1e-12);
    }

    #[test]
    fn a_raised_sublayer_is_extruded_into_blocks_not_filled() {
        let square = |x: f64| {
            [
                DVec2::new(x, 0.5),
                DVec2::new(x + 0.001, 0.5),
                DVec2::new(x + 0.001, 0.501),
                DVec2::new(x, 0.501),
            ]
        };
        let points: Vec<DVec2> = square(0.5).into_iter().chain(square(0.502)).collect();
        let fills = TileFills {
            polygons: Polygons {
                points: &points,
                ring_start: &[0, 4, 8],
                polygon_start: &[0, 1, 2],
            },
            feature: &[7, 9],
            start: &[0, 1, 2],
            raised: &[0, 1],
            tile: None,
            roofs: extrusion::Roofs::default(),
        };
        let lines = TileLines {
            lines: Polylines {
                points: &[],
                start: &[],
                feature: &[],
            },
            start: &[0, 0, 0],
        };
        let mesh = tessellate(&fills, &lines, false);

        // The first sublayer filled (two triangles), the second not
        assert_eq!(mesh.fill_ranges[0][0].1 - mesh.fill_ranges[0][0].0, 6);
        assert_eq!(mesh.fill_ranges[1][0].0, mesh.fill_ranges[1][0].1);
        // The second raised: a roof (two triangles) and four walls (two each), all of feature 9
        assert_eq!(mesh.block_ranges[0].0, mesh.block_ranges[0].1);
        assert_eq!(mesh.block_ranges[1].1 - mesh.block_ranges[1].0, (2 + 4 * 2) * 3);
        assert!(mesh.blocks.iter().all(|b| b.feature == 9));
        // Around the center of the extent, as the line pieces
        let c = mesh.origin();

        assert!(
            mesh.blocks
                .iter()
                .all(|b| (f64::from(b.offset[0]) + c.x - 0.5021).abs() < 0.001)
        );
    }

    #[test]
    fn raised_sublayers_follow_one_another_in_the_same_arrays() {
        let square = |x: f64| {
            [
                DVec2::new(x, 0.5),
                DVec2::new(x + 0.001, 0.5),
                DVec2::new(x + 0.001, 0.501),
                DVec2::new(x, 0.501),
            ]
        };
        let points: Vec<DVec2> = [0.5, 0.502, 0.504].into_iter().flat_map(square).collect();
        let fills = TileFills {
            polygons: Polygons {
                points: &points,
                ring_start: &[0, 4, 8, 12],
                polygon_start: &[0, 1, 2, 3],
            },
            feature: &[7, 9, 11],
            start: &[0, 1, 3],
            raised: &[1, 1],
            tile: None,
            roofs: extrusion::Roofs::default(),
        };
        let lines = TileLines {
            lines: Polylines {
                points: &[],
                start: &[],
                feature: &[],
            },
            start: &[0, 0, 0],
        };
        let mesh = tessellate(&fills, &lines, false);
        // A block: a roof (two triangles) and four walls (two each)
        let block = (2 + 4 * 2) * 3;

        assert_eq!(mesh.block_ranges, vec![(0, block), (block, 3 * block)]);
        // Each block's indices among its own vertices, each vertex with its polygon's feature
        let features = |range: (u32, u32)| {
            let mut f: Vec<u32> = mesh.block_indices[range.0 as usize..range.1 as usize]
                .iter()
                .map(|&i| mesh.blocks[i as usize].feature)
                .collect();

            f.dedup();
            f
        };

        assert_eq!(features((0, block)), vec![7]);
        assert_eq!(features((block, 2 * block)), vec![9]);
        assert_eq!(features((2 * block, 3 * block)), vec![11]);
        assert!(mesh.block_indices.iter().all(|&i| (i as usize) < mesh.blocks.len()));
    }

    #[test]
    fn the_tiles_around_come_nearest_first_within_the_view() {
        // Level 4, the center in tile (8, 5), a view over columns 8 to 10 and rows 4 to 6
        let center = DVec2::new(8.5, 5.5) / 16.0;
        let tiles = tiles_around(4, center, [0.0, 40.0, 45.0, 65.0], 9);

        assert_eq!(tiles[0], (8, 5));
        assert_eq!(tiles.len(), 9);
        assert!(
            tiles
                .iter()
                .all(|&(x, y)| (8..=10).contains(&x) && (4..=6).contains(&y)),
            "{tiles:?}"
        );
    }

    #[test]
    fn the_tiles_around_go_round_the_antimeridian_each_once() {
        // Level 2: the window from column -4 to 4 holds the whole world's columns
        let tiles = tiles_around(2, DVec2::new(0.01, 0.5), [-180.0, -85.0, 180.0, 85.0], 16);

        assert_eq!(tiles.len(), 16);
        assert!(tiles.contains(&(3, 1)) && tiles.contains(&(0, 2)));
    }
}
