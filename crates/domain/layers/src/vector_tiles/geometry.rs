//! A vector tile's geometry, from its styled features (`styles::style_tile`) to what the GPU takes, in the two steps of
//! the task that prepares a tile (`task::prepare_decoded`):
//!
//! 1. its features cut to the tile, in Mercator [0, 1] (`cut_tile`, a `CutTile`), in the order they are styled. A
//!    fill's or a building's polygons cut to the tile's square, each ring (Sutherland–Hodgman) with its roof; a line's
//!    runs inside the tile (Liang–Barsky), simplified to a quarter of a pixel; a fill's outline as its rings closed; a
//!    circle's points inside the tile; a background as the whole tile. A tile past the source's deepest level is cut
//!    from its tile there (overzoom: `source::Deeper`), as `MapLibre` does;
//! 2. the cut tile made ready for the GPU (`mesh_of`, a `TileMesh`), sublayer by sublayer: its fills triangulated, cut
//!    along the grid; its lines cut into pieces around the tile's center; the polygons of its raised sublayers (a
//!    style's `fill-extrusion` layers) extruded into blocks around the same center (`city::extrusion`).
//!
//! The columns of the cut tile are those the mesh is made from and the engine keeps for the fills (picked, drawn over
//! the relief) and the circles: the polygons of every sublayer one after the other, then the lines, then the points,
//! each with its styled feature and the first of each sublayer. Both steps run in the workers and on the native
//! application's threads, so that the frame's thread only uploads what comes out.

use super::source::Deeper;
use super::styles::{Source, StyledFeature, TileAt};
use crate::city::extrusion::{self, Block, Roofs};
use crate::city::{RoofMode, roof_number};
use crate::maplibre_style::Drawn;
use crate::maplibre_style::paint::Part;
use crate::maplibre_style::value::Value as StyleValue;
use crate::mvt::{GeometryType, RingKind, RingTurns, TileFeature, TileLayer, Value};
use glam::DVec2;
use isard_geodesy::crs::web_mercator_metres_at;
use isard_graphic_engine::scene::clip::{clip_line, clip_ring};
use isard_graphic_engine::scene::pieces::Piece;
use isard_graphic_engine::scene::polylines::{Polylines, lines_of};
use isard_graphic_engine::scene::shapes::{self, Polygons, Vertex};
use isard_graphic_engine::scene::simplify::{Distance, Scratch, simplify_into};
use isard_graphic_engine::scene::{bounds, points};
use std::ops::Range;

/// The share of a tile's extent a line is simplified to: a quarter of a pixel, a tile drawn 512 pixels across at its
/// zoom
const SIMPLIFY_EXTENT_SHARE: f64 = 1.0 / 2048.0;

/// The polygons of a tile, every sublayer's one after the other: polygon `p` has rings `polygon_start[p] ..
/// polygon_start[p + 1]`, ring `r` the points `points[ring_start[r] .. ring_start[r + 1]]`; each polygon its styled
/// feature and its block's roof
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fills {
    /// Every ring's points, x and y interleaved (Mercator)
    pub points: Vec<f64>,
    /// Where each ring starts (in points), and the end
    pub ring_start: Vec<u32>,
    /// Where each polygon starts (in rings), and the end
    pub polygon_start: Vec<u32>,
    /// Each polygon's styled feature
    pub feature: Vec<u32>,
    /// Each sublayer's first polygon, and the end
    pub fill_start: Vec<u32>,
    /// Each polygon's roof: its shape's number (`city::roof_number`; 0 none)
    pub roofs: Vec<u8>,
    /// Each polygon's roof height (metres; not a number: as its slopes make it)
    pub roof_heights: Vec<f32>,
    /// The whole outlines of the buildings with a sloped roof the tile cuts (Mercator, interleaved): their roof is
    /// built over it, its ridges going on in the next tile
    pub roof_outlines: Vec<f64>,
    /// Where each polygon's whole outline starts (in points), and the end (an empty one: the polygon is whole)
    pub roof_outline_start: Vec<u32>,
    /// Metres per Mercator unit at the tile's middle (its latitude's)
    pub roof_metres: f64,
}

/// The lines of a tile, every sublayer's one after the other: line `l` the points `points[start[l] .. start[l + 1]]`
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lines {
    /// Every line's points, x and y interleaved (Mercator)
    pub points: Vec<f64>,
    /// Where each line starts (in points), and the end
    pub start: Vec<u32>,
    /// Each line's styled feature
    pub feature: Vec<u32>,
    /// Each sublayer's first line, and the end
    pub line_start: Vec<u32>,
}

/// The points of a tile's circle sublayers
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Circles {
    /// Every point, x and y interleaved (Mercator)
    pub points: Vec<f64>,
    /// Each point's styled feature
    pub feature: Vec<u32>,
    /// Each sublayer's first point, and the end
    pub circle_start: Vec<u32>,
}

/// A tile's styled features cut to it (the first step of the module)
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CutTile {
    /// The polygons of the fills, backgrounds and buildings
    pub fills: Fills,
    /// The lines, and the fills' outlines
    pub lines: Lines,
    /// The circles' points
    pub circles: Circles,
    /// Each styled feature's sublayer
    pub sublayer: Vec<u16>,
    /// The tile's corners: west, north, east, south (Mercator)
    pub tile: [f64; 4],
}

/// The tile `at`'s styled features (`features`, as `styles::style_tile` lists them, of the tile's `layers`) cut to the
/// tile, in `sublayers` style layers, its buildings' roofs made by `roofs`
#[must_use]
pub fn cut_tile(
    features: &[StyledFeature],
    layers: &[TileLayer],
    at: &TileAt,
    roofs: RoofMode,
    sublayers: usize,
) -> CutTile {
    let place = Deeper::of(at, 0.0);
    let mut sink = Sink::new(at);
    let mut lists = PointLists::default();
    let mut next = 0;

    for (f, styled) in features.iter().enumerate() {
        let s = usize::from(styled.sublayer);

        // The sublayers up to this feature's start
        for _ in next..=s {
            sink.mark();
        }
        next = next.max(s + 1);
        sink.out.sublayer.push(styled.sublayer);

        let f = f as u32;
        let (layer, index) = match styled.source {
            Source::Background => {
                sink.background(f);
                continue;
            }
            Source::Feature { layer, feature } => (layer as usize, feature as usize),
        };
        let Some((data, feature)) = layers.get(layer).and_then(|data| Some((data, data.feature(index)?))) else {
            continue;
        };
        let extent = f64::from(data.extent);
        // In the units of the tile cut (the source's but past its deepest level)
        let deeper = Deeper { extent, ..place };
        // A polygon in a line layer is drawn as its outline
        let outlined = styled.part == Part::Outline
            || (styled.drawn == Drawn::Line && feature.geometry_type() == GeometryType::Polygon);
        // Its outline's own lines, else its rings, closed
        let outline = feature.outline().filter(|_| outlined);
        let closed = outlined && outline.is_none();

        match outline {
            Some(lines) => lists.read(lines, &deeper),
            None => lists.read(feature.geometry(), &deeper),
        }

        match (styled.drawn, styled.part) {
            (_, Part::Outline) | (Drawn::Line, _) => sink.lines(&lists, closed, f, extent),
            (Drawn::Circle, _) => sink.circles(&lists, f, extent),
            (Drawn::Extrusion, _) => sink.polygons(&lists, f, roof_of(feature, roofs), extent),
            (Drawn::Fill | Drawn::Background, _) => sink.polygons(&lists, f, (0, f32::NAN), extent),
        }
    }
    for _ in next..sublayers {
        sink.mark();
    }

    sink.done()
}

/// A building's roof: its shape's number by the `mode` (`city::roof_number`, from `roof:shape` or `roof_shape`) and its
/// height (`roof:height` or `roof_height`: `roof_height`)
fn roof_of(feature: TileFeature, mode: RoofMode) -> (u8, f32) {
    let first = |names: [&str; 2]| names.into_iter().find_map(|name| feature.property(name));
    let shape = first(["roof:shape", "roof_shape"]);

    (
        roof_number(shape.and_then(Value::string), mode),
        roof_height(first(["roof:height", "roof_height"])),
    )
}

/// A roof's height (metres) from its value, read as JavaScript's `Number()` reads it; not a number without
fn roof_height(value: Option<Value>) -> f32 {
    value.map_or(f64::NAN, |v| StyleValue::from(v).number()) as f32
}

/// A feature's point lists in the units of the tile cut, in one buffer read again for each feature
#[derive(Default)]
struct PointLists {
    points: Vec<DVec2>,
    /// Where each list ends in `points`
    ends: Vec<usize>,
}

impl PointLists {
    /// A feature's point `lists`, in the units of the tile `deeper` says (the source tile's own at its level)
    fn read<'a>(&mut self, lists: impl Iterator<Item = &'a [[i32; 2]]>, deeper: &Deeper) {
        self.points.clear();
        self.ends.clear();
        for part in lists {
            self.points.extend(part.iter().map(|&p| deeper.point(p)));
            self.ends.push(self.points.len());
        }
    }

    /// Its point lists
    fn iter(&self) -> impl Iterator<Item = &[DVec2]> {
        let mut start = 0;

        self.ends.iter().map(move |&end| {
            let list = &self.points[start..end];

            start = end;
            list
        })
    }
}

/// Where the tile is in Mercator: its column and row, and the tiles across the world at its level
#[derive(Clone, Copy)]
struct Frame {
    corner: DVec2,
    n: f64,
}

impl Frame {
    /// A point of the tile (`extent` units across) in Mercator
    fn mercator(self, p: DVec2, extent: f64) -> [f64; 2] {
        [
            (self.corner.x + p.x / extent) / self.n,
            (self.corner.y + p.y / extent) / self.n,
        ]
    }
}

/// The columns being filled, the tile, and what is reused from line to line
struct Sink {
    out: CutTile,
    frame: Frame,
    /// A line's points, and its simplified run
    line: Vec<DVec2>,
    run: Vec<DVec2>,
    scratch: Scratch,
}

impl Sink {
    fn new(at: &TileAt) -> Self {
        let n = f64::from(1u32 << at.z.min(31));
        let (x, y) = (f64::from(at.x), f64::from(at.y));

        Self {
            out: CutTile {
                fills: Fills {
                    roof_metres: web_mercator_metres_at((y + 0.5) / n),
                    ..Fills::default()
                },
                tile: [x / n, y / n, (x + 1.0) / n, (y + 1.0) / n],
                ..CutTile::default()
            },
            frame: Frame {
                corner: DVec2::new(x, y),
                n,
            },
            line: Vec::new(),
            run: Vec::new(),
            scratch: Scratch::default(),
        }
    }

    /// The next sublayer starts: where each sublayer's polygons, lines and circles end so far
    fn mark(&mut self) {
        let out = &mut self.out;

        out.fills.fill_start.push(out.fills.polygon_start.len() as u32);
        out.lines.line_start.push(out.lines.start.len() as u32);
        out.circles.circle_start.push(out.circles.feature.len() as u32);
    }

    /// A polygon of styled feature `f` starts, with its roof
    fn polygon(&mut self, f: u32, (roof, height): (u8, f32)) {
        let fills = &mut self.out.fills;

        fills.polygon_start.push(fills.ring_start.len() as u32);
        fills.feature.push(f);
        fills.roofs.push(roof);
        fills.roof_heights.push(height);
        fills.roof_outline_start.push((fills.roof_outlines.len() / 2) as u32);
    }

    /// A background: the whole tile filled
    fn background(&mut self, f: u32) {
        self.polygon(f, (0, f32::NAN));

        let [west, north, east, south] = self.out.tile;
        let fills = &mut self.out.fills;

        fills.ring_start.push((fills.points.len() / 2) as u32);
        fills
            .points
            .extend([west, north, east, north, east, south, west, south]);
    }

    /// Each point inside the tile (one on its east or south edge is the next tile's: drawn once)
    fn circles(&mut self, lists: &PointLists, f: u32, extent: f64) {
        for &p in &lists.points {
            if p.x < 0.0 || p.y < 0.0 || p.x >= extent || p.y >= extent {
                continue;
            }

            let circles = &mut self.out.circles;

            circles.points.extend(self.frame.mercator(p, extent));
            circles.feature.push(f);
        }
    }

    /// A feature's point lists as lines of `f` cut to the tile, simplified (`closed`: a polygon's rings, each closed: its
    /// outline)
    fn lines(&mut self, lists: &PointLists, closed: bool, f: u32, extent: f64) {
        let (min, max) = (DVec2::ZERO, DVec2::splat(extent));
        let frame = self.frame;
        let mut line = std::mem::take(&mut self.line);
        let mut run = std::mem::take(&mut self.run);

        for list in lists.iter() {
            line.clear();
            line.extend_from_slice(list);
            if closed && let Some(&first) = list.first() {
                line.push(first);
            }
            clip_line(&line, min, max, |clipped| {
                run.clear();
                simplify_into(
                    clipped,
                    extent * SIMPLIFY_EXTENT_SHARE,
                    Distance::ToSegment,
                    &mut run,
                    &mut self.scratch,
                );

                let lines = &mut self.out.lines;

                lines.start.push((lines.points.len() / 2) as u32);
                lines.feature.push(f);
                lines.points.extend(run.iter().flat_map(|&p| frame.mercator(p, extent)));
            });
        }
        self.line = line;
        self.run = run;
    }

    /// A feature's polygons cut to the tile (`mvt::RingTurns`: a hole is dropped with an outline cut away), their
    /// outlines clockwise on screen from here, with their roof; a building with a sloped roof the tile cuts keeps its
    /// whole outline
    fn polygons(&mut self, rings: &PointLists, f: u32, roof: (u8, f32), extent: f64) {
        let mut outline = false;
        let mut turns = RingTurns::default();

        for ring in rings.iter() {
            let Some(kind) = turns.kind(shapes::area(ring)) else {
                continue;
            };
            let starts = kind == RingKind::Outline;

            if !starts && !outline {
                continue;
            }

            let mut ring = ring.to_vec();

            // The walls of its extrusion face outwards by the way it turns
            if turns.reversed() {
                ring.reverse();
            }

            // A sloped roof (or one to generate) over a building the tile cuts: its whole outline
            let crosses = |p: &DVec2| p.x < 0.0 || p.y < 0.0 || p.x > extent || p.y > extent;
            let whole = (starts && roof.0 > 1 && ring.iter().any(crosses)).then(|| ring.clone());
            let clipped = clip_ring(ring, DVec2::ZERO, DVec2::splat(extent));

            if starts {
                outline = clipped.len() >= 3;
            }
            if clipped.len() < 3 {
                continue;
            }
            if starts {
                self.polygon(f, roof);
                if let Some(whole) = whole {
                    let frame = self.frame;

                    self.out
                        .fills
                        .roof_outlines
                        .extend(whole.iter().flat_map(|&p| frame.mercator(p, extent)));
                }
            }

            let (frame, fills) = (self.frame, &mut self.out.fills);

            fills.ring_start.push((fills.points.len() / 2) as u32);
            fills
                .points
                .extend(clipped.iter().flat_map(|&p| frame.mercator(p, extent)));
        }
    }

    /// The columns once every sublayer is in (the ends of the last ones closed)
    fn done(mut self) -> CutTile {
        self.mark();

        let out = &mut self.out;

        out.fills.ring_start.push((out.fills.points.len() / 2) as u32);
        out.fills.polygon_start.push(out.fills.ring_start.len() as u32 - 1);
        out.fills
            .roof_outline_start
            .push((out.fills.roof_outlines.len() / 2) as u32);
        out.lines.start.push((out.lines.points.len() / 2) as u32);

        self.out
    }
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

/// A tile made ready for the GPU (the second step of the module): its fills triangulated, its lines cut into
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

    /// A sink over tile 0/0/0
    fn sink() -> Sink {
        Sink::new(&TileAt {
            z: 0,
            x: 0,
            y: 0,
            source_max_zoom: 14,
            deepest: 18,
            covered: &[],
        })
    }

    /// Point lists as a feature's
    fn point_lists(lists: &[Vec<DVec2>]) -> PointLists {
        PointLists {
            points: lists.concat(),
            ends: lists
                .iter()
                .scan(0, |end, list| {
                    *end += list.len();
                    Some(*end)
                })
                .collect(),
        }
    }

    fn ring(points: &[[f64; 2]]) -> Vec<DVec2> {
        points.iter().map(|&[x, y]| DVec2::new(x, y)).collect()
    }

    #[test]
    fn a_polygon_across_the_edge_keeps_its_part_and_its_hole_goes_with_an_outline_cut_away() {
        let mut s = sink();
        // An outline from -10 to 10 (its quarter inside), then a polygon outside the tile with its hole
        let rings = [
            ring(&[
                [-10.0, -10.0],
                [10.0, -10.0],
                [10.0, 10.0],
                [-10.0, 10.0],
                [-10.0, -10.0],
            ]),
            ring(&[
                [200.0, 200.0],
                [300.0, 200.0],
                [300.0, 300.0],
                [200.0, 300.0],
                [200.0, 200.0],
            ]),
            ring(&[
                [210.0, 210.0],
                [210.0, 220.0],
                [220.0, 220.0],
                [220.0, 210.0],
                [210.0, 210.0],
            ]),
        ];

        s.polygons(&point_lists(&rings), 7, (0, f32::NAN), 100.0);

        let out = s.done();

        assert_eq!(out.fills.polygon_start, [0, 1]);
        assert_eq!(out.fills.feature, [7]);
        assert_eq!(out.fills.ring_start, [0, 4]);
        assert!(out.fills.points.iter().all(|&v| (0.0..=0.1).contains(&v)));
    }

    #[test]
    fn a_polygon_whose_rings_turn_the_other_way_is_the_same_polygon() {
        // An outline and its hole, then the same turning the other way (a version 1 tile's may)
        let outline = ring(&[[10.0, 10.0], [90.0, 10.0], [90.0, 90.0], [10.0, 90.0], [10.0, 10.0]]);
        let hole = ring(&[[20.0, 20.0], [20.0, 30.0], [30.0, 30.0], [30.0, 20.0], [20.0, 20.0]]);
        let reversed = [&outline, &hole].map(|ring| ring.iter().rev().copied().collect::<Vec<_>>());
        let cut = |rings: &[Vec<DVec2>]| {
            let mut s = sink();

            s.polygons(&point_lists(rings), 7, (0, f32::NAN), 100.0);

            s.done().fills
        };
        let (expected, fills) = (cut(&[outline, hole]), cut(&reversed));

        assert_eq!(expected.polygon_start, [0, 2]);
        assert_eq!(fills.polygon_start, expected.polygon_start);
        assert_eq!(fills.ring_start, expected.ring_start);

        // Each ring turns as the specification's, the way the walls of a building face
        let turns = |fills: &Fills| {
            let points: Vec<DVec2> = fills
                .points
                .as_chunks::<2>()
                .0
                .iter()
                .map(|&p| DVec2::from(p))
                .collect();

            fills
                .ring_start
                .windows(2)
                .map(|ends| shapes::area(&points[ends[0] as usize..ends[1] as usize]) > 0.0)
                .collect::<Vec<_>>()
        };

        assert_eq!(turns(&expected), [true, false]);
        assert_eq!(turns(&fills), [true, false]);
    }

    #[test]
    fn a_line_is_cut_to_the_tile_and_a_ring_outlined_closed() {
        let mut s = sink();

        s.lines(&point_lists(&[ring(&[[50.0, 50.0], [150.0, 50.0]])]), false, 1, 100.0);
        s.lines(
            &point_lists(&[ring(&[[10.0, 10.0], [20.0, 10.0], [20.0, 20.0]])]),
            true,
            2,
            100.0,
        );

        let out = s.done();

        assert_eq!(out.lines.feature, [1, 2]);
        // The first stops at the tile's east edge, the second closed
        assert_eq!(&out.lines.points[..4], &[0.5, 0.5, 1.0, 0.5]);
        assert_eq!(out.lines.start, [0, 2, 6]);
        assert_eq!(&out.lines.points[10..], &[0.1, 0.1]);
    }

    #[test]
    fn circles_on_the_east_or_south_edge_are_the_next_tile_s() {
        let mut s = sink();

        s.circles(
            &point_lists(&[ring(&[[0.0, 0.0], [100.0, 50.0], [50.0, 100.0], [99.0, 99.0]])]),
            3,
            100.0,
        );

        let out = s.done();

        assert_eq!(out.circles.points, [0.0, 0.0, 0.99, 0.99]);
        assert_eq!(out.circles.feature, [3, 3]);
    }

    #[test]
    fn a_roof_s_height_is_its_number_or_its_text_s() {
        assert_eq!(roof_height(Some(Value::Number(3.0))), 3.0);
        assert_eq!(roof_height(Some(Value::String(" 4.5 "))), 4.5);
        assert!(roof_height(Some(Value::String("tall"))).is_nan());
        assert!(roof_height(None).is_nan());
    }

    #[test]
    fn a_sloped_roof_cut_by_the_tile_keeps_its_whole_outline() {
        let mut s = sink();
        let building = [ring(&[
            [90.0, 10.0],
            [110.0, 10.0],
            [110.0, 20.0],
            [90.0, 20.0],
            [90.0, 10.0],
        ])];

        s.polygons(&point_lists(&building), 0, (3, 8.0), 100.0);
        s.polygons(&point_lists(&building), 1, (1, 8.0), 100.0);

        let out = s.done();

        // The gabled one's five points, the flat one's none
        assert_eq!(out.fills.roof_outline_start, [0, 5, 5]);
        assert_eq!(out.fills.roofs, [3, 1]);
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
