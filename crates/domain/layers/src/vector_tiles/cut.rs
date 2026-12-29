//! A tile's styled features cut to the tile, in Mercator [0, 1]: what `vectors()` draws of each, in the order they
//! are styled (`styles::style_tile`). A fill's or a building's polygons cut to the tile's square, each ring
//! (Sutherland–Hodgman) with its roof; a line's runs inside the tile (Liang–Barsky), simplified to a quarter of a pixel;
//! a fill's outline as its rings closed; a circle's points inside the tile; a background as the whole tile. A tile past
//! the source's deepest level is cut from its tile there (overzoom: `source::Deeper`), as `MapLibre` does.
//!
//! The columns are those the mesh is made from (`mesh::tessellate`) and the engine keeps for the fills (picked, drawn
//! over the relief) and the circles: the polygons of every sublayer one after the other, then the lines, then the
//! points, each with its styled feature and the first of each sublayer.

use super::source::Deeper;
use super::styles::{Source, StyledFeature, TileAt};
use crate::city::{RoofMode, roof_number};
use crate::maplibre_style::Drawn;
use crate::maplibre_style::paint::Part;
use crate::maplibre_style::value::Value as StyleValue;
use crate::mvt::{GeometryType, RingKind, RingTurns, TileFeature, TileLayer, Value};
use glam::DVec2;
use isard_geodesy::crs::web_mercator_metres_at;
use isard_graphic_engine::scene::clip::{clip_line, clip_ring};
use isard_graphic_engine::scene::shapes;
use isard_graphic_engine::scene::simplify::{Distance, Scratch, simplify_into};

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

/// A tile's styled features cut to it (see the module)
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
    let levels_past = u32::from(at.z.saturating_sub(at.source_max_zoom));
    let mut sink = Sink::new(at);
    let mut parts = Parts::default();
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
        let deeper = Deeper {
            levels: levels_past,
            offset: (
                at.x - ((at.x >> levels_past) << levels_past),
                at.y - ((at.y >> levels_past) << levels_past),
            ),
            extent,
        };
        // A polygon in a line layer is drawn as its outline
        let outlined = styled.part == Part::Outline
            || (styled.drawn == Drawn::Line && feature.geometry_type() == GeometryType::Polygon);
        // Its outline's own lines, else its rings, closed
        let outline = feature.outline().filter(|_| outlined);
        let closed = outlined && outline.is_none();

        match outline {
            Some(lines) => parts.read(lines, &deeper),
            None => parts.read(feature.geometry(), &deeper),
        }

        match (styled.drawn, styled.part) {
            (_, Part::Outline) | (Drawn::Line, _) => sink.lines(&parts, closed, f, extent),
            (Drawn::Circle, _) => sink.circles(&parts, f, extent),
            (Drawn::Extrusion, _) => sink.polygons(&parts, f, roof_of(feature, roofs), extent),
            (Drawn::Fill | Drawn::Background, _) => sink.polygons(&parts, f, (0, f32::NAN), extent),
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
struct Parts {
    points: Vec<DVec2>,
    /// Where each list ends in `points`
    ends: Vec<usize>,
}

impl Parts {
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
    fn circles(&mut self, parts: &Parts, f: u32, extent: f64) {
        for &p in &parts.points {
            if p.x < 0.0 || p.y < 0.0 || p.x >= extent || p.y >= extent {
                continue;
            }

            let circles = &mut self.out.circles;

            circles.points.extend(self.frame.mercator(p, extent));
            circles.feature.push(f);
        }
    }

    /// A feature's parts as lines of `f` cut to the tile, simplified (`closed`: a polygon's rings, each closed: its
    /// outline)
    fn lines(&mut self, parts: &Parts, closed: bool, f: u32, extent: f64) {
        let (min, max) = (DVec2::ZERO, DVec2::splat(extent));
        let frame = self.frame;
        let mut line = std::mem::take(&mut self.line);
        let mut run = std::mem::take(&mut self.run);

        for part in parts.iter() {
            line.clear();
            line.extend_from_slice(part);
            if closed && let Some(&first) = part.first() {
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
    fn polygons(&mut self, rings: &Parts, f: u32, roof: (u8, f32), extent: f64) {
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
    fn parts(lists: &[Vec<DVec2>]) -> Parts {
        Parts {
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

        s.polygons(&parts(&rings), 7, (0, f32::NAN), 100.0);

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

            s.polygons(&parts(rings), 7, (0, f32::NAN), 100.0);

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

        s.lines(&parts(&[ring(&[[50.0, 50.0], [150.0, 50.0]])]), false, 1, 100.0);
        s.lines(
            &parts(&[ring(&[[10.0, 10.0], [20.0, 10.0], [20.0, 20.0]])]),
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
            &parts(&[ring(&[[0.0, 0.0], [100.0, 50.0], [50.0, 100.0], [99.0, 99.0]])]),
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

        s.polygons(&parts(&building), 0, (3, 8.0), 100.0);
        s.polygons(&parts(&building), 1, (1, 8.0), 100.0);

        let out = s.done();

        // The gabled one's five points, the flat one's none
        assert_eq!(out.fills.roof_outline_start, [0, 5, 5]);
        assert_eq!(out.fills.roofs, [3, 1]);
    }
}
