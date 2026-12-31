//! A vector tile's geometry made ready for the GPU: its fills triangulated sublayer by sublayer (each style layer's
//! polygons one after the other, cut along the grid), its lines cut into pieces
//! around the tile's center, the polygons of its raised sublayers (a style's `fill-extrusion` layers) extruded into
//! blocks around the same center (`city::extrusion`). Run in the task that prepares a tile (`task`), in the
//! workers and on the native application's threads alike, so that the frame's thread only uploads what comes
//! out.

use super::cut::CutTile;
use crate::city::extrusion::{self, Block, Roofs};
use glam::DVec2;
use isard_graphic_engine::scene::pieces::Piece;
use isard_graphic_engine::scene::polylines::{Polylines, lines_of};
use isard_graphic_engine::scene::shapes::{self, Polygons, Vertex};
use isard_graphic_engine::scene::{bounds, points};
use std::ops::Range;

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

/// Fill geometry of a tile: the polygons of every sublayer, one after the other
pub struct TileFills<'a> {
    /// The polygons, Mercator 0-1
    pub polygons: Polygons<'a>,
    /// Feature of each polygon (in the tile's table)
    pub feature: &'a [u32],
    /// First polygon of each sublayer, and the end
    pub start: &'a [u32],
    /// Per sublayer: whether its polygons are raised into blocks rather than filled; missing: filled
    pub raised: &'a [bool],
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
    /// Per sublayer: its fills' triangles (indices: first, end)
    pub fill_ranges: Vec<(u32, u32)>,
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
    /// Per sublayer, the box of its fills' points (west, north, east, south: Mercator; `NOWHERE` without any): a page
    /// of the ground it does not reach draws nothing of it
    pub fill_boxes: Vec<[f64; 4]>,
    /// Per sublayer, the box of its lines' points, the same
    pub line_boxes: Vec<[f64; 4]>,
}

/// The box of no point: it reaches nowhere
pub const NOWHERE: [f64; 4] = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];

/// The box of `points` (`NOWHERE` without any)
fn box_of(points: &[DVec2]) -> [f64; 4] {
    bounds(points).map_or(NOWHERE, |(min, max)| [min.x, min.y, max.x, max.y])
}

/// The box of the points `starts[part.start]..starts[part.end]` (a sublayer's lines, each from its first point)
fn part_box(points: &[DVec2], starts: &[u32], part: &Range<usize>) -> [f64; 4] {
    let at = |k: usize| {
        starts
            .get(k)
            .map_or(points.len(), |&start| (start as usize).min(points.len()))
    };

    box_of(points.get(at(part.start)..at(part.end)).unwrap_or_default())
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

/// The fills of a tile for the GPU: the vertices, the triangles, and per sublayer its triangles (indices: first, end)
pub type FillMesh = (Vec<Vertex>, Vec<u32>, Vec<(u32, u32)>);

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

/// The polygons triangulated sublayer by sublayer (`parts`: the polygons of each; those `raised` left out):
/// the vertices (each with the feature of its polygon, `polygon_feature`), the triangles, and per sublayer its
/// triangles
#[must_use]
pub fn fill_mesh(polygons: &Polygons, polygon_feature: &[u32], parts: &[Range<usize>], raised: &[bool]) -> FillMesh {
    let mut vertices: Vec<Vertex> = Vec::new();
    let mut indices: Vec<u32> = Vec::new();
    let mut ranges = Vec::with_capacity(parts.len());

    for (s, part) in parts.iter().enumerate() {
        // A raised sublayer has blocks, not fills
        if raised.get(s) == Some(&true) {
            let at = indices.len() as u32;

            ranges.push((at, at));
            continue;
        }

        let mesh = shapes::triangulate(&sublayer_polygons(polygons, part), shapes::SQUARE);
        let base = vertices.len() as u32;
        let first = indices.len() as u32;

        // Polygon numbers of the sublayer to features
        vertices.extend(mesh.vertices.iter().map(|v| Vertex {
            feature: feature_of(polygon_feature, part, v.feature),
            ..*v
        }));
        indices.extend(mesh.indices.iter().map(|i| i + base));

        ranges.push((first, indices.len() as u32));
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
    raised: &[bool],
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

        if raised.get(s) == Some(&true) {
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

/// A tile's corners (west, north, east, south, Mercator) as its north-west and south-east points
#[must_use]
pub fn tile_corners([west, north, east, south]: [f64; 4]) -> [DVec2; 2] {
    [DVec2::new(west, north), DVec2::new(east, south)]
}

/// A tile made ready for the GPU (see the module): its fills triangulated, its lines cut into
/// pieces around the center of everything
#[must_use]
pub fn tessellate(fills: &TileFills, lines: &TileLines) -> TileMesh {
    let line_points = points(lines.lines.points);
    let extent = [bounds(fills.polygons.points), bounds(&line_points)]
        .into_iter()
        .flatten()
        .reduce(|(a, b), (c, d)| (a.min(c), b.max(d)));
    let (min, max) = extent.unwrap_or((DVec2::ZERO, DVec2::ZERO));
    let (pieces, line_table, line_ranges) = line_mesh(lines, (min + max) / 2.0);
    let polygon_count = fills.polygons.polygon_start.len().saturating_sub(1);
    let fill_parts = parts(fills.start, polygon_count);
    let line_parts = parts(lines.start, lines.lines.start.len().saturating_sub(1));
    // A polygon's first point, through its first ring's
    let polygon_points: Vec<u32> = fills
        .polygons
        .polygon_start
        .iter()
        .map(|&ring| {
            fills
                .polygons
                .ring_start
                .get(ring as usize)
                .copied()
                .unwrap_or(u32::MAX)
        })
        .collect();
    let fill_boxes = fill_parts
        .iter()
        .map(|part| part_box(fills.polygons.points, &polygon_points, part))
        .collect();
    let line_boxes = line_parts
        .iter()
        .map(|part| part_box(&line_points, lines.lines.start, part))
        .collect();
    let (vertices, indices, fill_ranges) = fill_mesh(&fills.polygons, fills.feature, &fill_parts, fills.raised);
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
        pieces,
        line_table,
        line_ranges,
        blocks,
        block_indices,
        block_ranges,
        min,
        max,
        fill_boxes,
        line_boxes,
    }
}

/// A cut tile made ready for the GPU (`tessellate`): the polygons of the `raised` sublayers extruded
#[must_use]
pub fn mesh_of(cut: &CutTile, raised: &[bool]) -> TileMesh {
    let (fills, lines) = (&cut.fills, &cut.lines);
    let polygon_points = points(&fills.points);
    let outlines = points(&fills.roof_outlines);
    let fills = TileFills {
        polygons: Polygons {
            points: &polygon_points,
            ring_start: &fills.ring_start,
            polygon_start: &fills.polygon_start,
        },
        feature: &fills.feature,
        start: &fills.fill_start,
        raised,
        tile: Some(tile_corners(cut.tile)),
        roofs: Roofs {
            shapes: &fills.roofs,
            heights: &fills.roof_heights,
            outlines: &outlines,
            outline_start: &fills.roof_outline_start,
            metres: fills.roof_metres,
        },
    };
    let lines = TileLines {
        lines: Polylines {
            points: &lines.points,
            start: &lines.start,
            feature: &lines.feature,
        },
        start: &lines.line_start,
    };

    tessellate(&fills, &lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_are_clamped_and_never_run_backwards() {
        assert_eq!(parts(&[0, 2, 5], 5), vec![0..2, 2..5]);
        // Past the items, backwards, empty: clamped
        assert_eq!(parts(&[0, 9, 3, 3], 4), vec![0..4, 4..4, 4..4]);
        assert_eq!(parts(&[], 3), Vec::<Range<usize>>::new());
        assert_eq!(parts(&[0], 3), Vec::<Range<usize>>::new());
    }

    #[test]
    fn each_sublayer_has_the_box_of_its_own_points() {
        let points = [
            DVec2::new(0.1, 0.1),
            DVec2::new(0.2, 0.3),
            DVec2::new(0.6, 0.7),
            DVec2::new(0.9, 0.8),
        ];
        // Three sublayers: the first two points, none, the last two
        assert_eq!(part_box(&points, &[0, 2, 4], &(0..1)), [0.1, 0.1, 0.2, 0.3]);
        assert_eq!(part_box(&points, &[0, 2, 4], &(1..1)), NOWHERE);
        assert_eq!(part_box(&points, &[0, 2, 4], &(1..2)), [0.6, 0.7, 0.9, 0.8]);
        // Starts past the points: clamped
        assert_eq!(part_box(&points, &[0, 9], &(0..1)), [0.1, 0.1, 0.9, 0.8]);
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
        let mesh = tessellate(&fills, &lines);

        // Two triangles a square
        assert_eq!(mesh.fill_ranges, vec![(0, 6), (6, 12)]);
        assert_eq!(mesh.indices.len(), 12);
        // The vertices carry the features
        let features: Vec<u32> = mesh.vertices.iter().map(|v| v.feature).collect();

        assert!(features.contains(&7) && features.contains(&9));
        assert!(features.iter().all(|f| *f == 7 || *f == 9));
        // The line in the second sublayer, around the center of everything
        assert_eq!(mesh.line_ranges[0].0, mesh.line_ranges[0].1);
        assert!(mesh.line_ranges[1].1 > mesh.line_ranges[1].0);
        assert_eq!(
            mesh.line_table,
            vec![3.0, (DVec2::new(0.503, 0.501) - DVec2::splat(0.5)).length() as f32]
        );
        assert_eq!(mesh.min, DVec2::new(0.5, 0.5));
        assert_eq!(mesh.max, DVec2::new(0.503, 0.501));
        assert!((mesh.origin() - DVec2::new(0.5015, 0.5005)).length() < 1e-12);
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
            raised: &[false, true],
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
        let mesh = tessellate(&fills, &lines);

        // The first sublayer filled (two triangles), the second not
        assert_eq!(mesh.fill_ranges, vec![(0, 6), (6, 6)]);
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
            raised: &[true, true],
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
        let mesh = tessellate(&fills, &lines);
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
}
