//! The street furniture of a tile, from OpenMapTiles' layers: its points of interest of the street where they stand
//! (bus stops' shelters, waste baskets, post boxes, drinking fountains, bicycle racks), each facing the nearest street;
//! benches along the pedestrian streets and the paths of the parks and gardens. The same each time the tile is cut

use super::{
    Placed, beside_line, hash, in_tile, is, layer_named, line_anchors, lon_lat, text_of, thinned, tile_metres,
};
use crate::city::in_rings;
use crate::vector_tiles::mvt::{GeometryType, TileFeature, TileLayer};
use isard_map::camera::tiles::TileId;
use std::collections::HashMap;
use std::f64::consts::PI;

/// The kinds of street furniture, in the order of their models (`Placed::kind`)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Kind {
    /// A bus stop's shelter
    Shelter,
    /// A waste basket
    Bin,
    /// A post box
    Postbox,
    /// A drinking fountain
    Fountain,
    /// A bicycle rack
    Rack,
    /// A bench
    Bench,
}

impl Kind {
    /// The kind of a point of interest by its OpenMapTiles subclass
    fn of_subclass(subclass: &str) -> Option<Self> {
        Some(match subclass {
            "bus_stop" => Self::Shelter,
            "waste_basket" => Self::Bin,
            "post_box" => Self::Postbox,
            "drinking_water" => Self::Fountain,
            "bicycle_parking" => Self::Rack,
            _ => return None,
        })
    }
}

/// The layers of OpenMapTiles' tiles the furniture is placed from: the points of interest, the streets, the lawns
pub const LAYERS: [&str; 3] = ["poi", "transportation", "landcover"];

/// The streets a piece of furniture faces: OpenMapTiles' classes of roads
const STREETS: [&str; 6] = ["primary", "secondary", "tertiary", "minor", "service", "trunk"];

/// Metres a piece of furniture looks for its street within
const FACING_METRES: f64 = 25.0;

/// Benches along a pedestrian street (every other one on its other side): metres apart, metres from its middle
const STREET_BENCHES: [f64; 2] = [24.0, 3.2];

/// Benches along a park's path: metres apart, metres from its middle
const PATH_BENCHES: [f64; 2] = [18.0, 1.3];

/// A segment: its start and end, tile units
type Segment = [f64; 4];

/// The streets' segments in a grid of cells as wide as the distance looked within: each search reads nine cells
struct Streets {
    cell: f64,
    cells: HashMap<(i64, i64), Vec<Segment>>,
}

impl Streets {
    fn new<'a>(lines: impl Iterator<Item = &'a [[i32; 2]]>, cell: f64) -> Self {
        let mut cells: HashMap<(i64, i64), Vec<Segment>> = HashMap::new();
        let at = |v: f64| (v / cell).floor() as i64;

        for line in lines {
            for w in line.windows(2) {
                let ([ax, ay], [bx, by]) = (w[0].map(f64::from), w[1].map(f64::from));

                for cx in at(ax.min(bx))..=at(ax.max(bx)) {
                    for cy in at(ay.min(by))..=at(ay.max(by)) {
                        cells.entry((cx, cy)).or_default().push([ax, ay, bx, by]);
                    }
                }
            }
        }

        Self { cell, cells }
    }

    /// The heading of something at `[px, py]` facing the nearest street within the cell's width, else `own`
    fn facing(&self, [px, py]: [f64; 2], own: f64) -> f64 {
        let (mut best, mut nx, mut ny) = (self.cell * self.cell, 0.0, 0.0);
        let (cx, cy) = ((px / self.cell).floor() as i64, (py / self.cell).floor() as i64);

        for gx in cx - 1..=cx + 1 {
            for gy in cy - 1..=cy + 1 {
                for &[ax, ay, bx, by] in self.cells.get(&(gx, gy)).into_iter().flatten() {
                    let (dx, dy) = (bx - ax, by - ay);
                    let length = dx * dx + dy * dy;
                    let t = if length > 0.0 {
                        (((px - ax) * dx + (py - ay) * dy) / length).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    let (ex, ey) = (ax + t * dx - px, ay + t * dy - py);
                    let d = ex * ex + ey * ey;

                    if d < best {
                        (best, nx, ny) = (d, ex, ey);
                    }
                }
            }
        }

        if nx == 0.0 && ny == 0.0 {
            return own;
        }

        // Its front toward the street (y towards the south in the tile)
        nx.atan2(-ny) * 180.0 / PI
    }
}

/// A lawn of a park or garden: its rings and the bounds of its outline (most points tested are outside them)
struct Green<'a> {
    rings: Vec<&'a [[i32; 2]]>,
    bounds: [f64; 4],
}

/// Whether a point lies on a lawn
fn in_green(green: &[Green<'_>], [px, py]: [f64; 2]) -> bool {
    green.iter().any(|g| {
        let [x0, y0, x1, y1] = g.bounds;

        px >= x0 && px <= x1 && py >= y0 && py <= y1 && in_rings(g.rings.iter().copied(), [px, py])
    })
}

/// The lawns of a tile's `landcover`
fn lawns(layer: Option<&TileLayer>) -> Vec<Green<'_>> {
    let features = layer.into_iter().flat_map(TileLayer::features);

    features
        .filter(|&f| is(f, GeometryType::Polygon) && text_of(f, "class") == "grass")
        .map(|f| {
            let rings: Vec<&[[i32; 2]]> = f.geometry().collect();
            let outer = rings.first().copied().unwrap_or_default();
            let bounds = outer.iter().fold(
                [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY],
                |[x0, y0, x1, y1], &[x, y]| {
                    let (x, y) = (f64::from(x), f64::from(y));

                    [x0.min(x), y0.min(y), x1.max(x), y1.max(y)]
                },
            );

            Green { rings, bounds }
        })
        .collect()
}

/// The street furniture of a tile, facing its street or path; past `max_objects`, thinned evenly
#[must_use]
pub fn furniture(layers: &[TileLayer], tile: TileId, max_objects: usize) -> Vec<Placed> {
    let [poi, roads, lawns_layer] = LAYERS.map(|name| layer_named(layers, name));
    let extent = f64::from(roads.or(poi).map_or(4096, |l| l.extent));
    // Tile units a metre at the tile's middle
    let units = extent / tile_metres(tile);
    let road_features = || roads.into_iter().flat_map(TileLayer::features);
    let streets = road_features()
        .filter(|&f| is(f, GeometryType::Line) && STREETS.contains(&text_of(f, "class").as_str()))
        .flat_map(TileFeature::geometry);
    let streets = Streets::new(streets, FACING_METRES * units);
    let green = lawns(lawns_layer);
    let mut found = Vec::new();
    let mut push = |at: [f64; 2], heading: f64, rank: f64, kind: Kind| {
        if in_tile(at, extent) {
            let [lon, lat] = lon_lat(tile, extent, at);

            found.push(Placed {
                lon,
                lat,
                scale: 1.0,
                heading,
                rank,
                kind: kind as u8,
            });
        }
    };

    for feature in poi.into_iter().flat_map(TileLayer::features) {
        let Some(kind) = Kind::of_subclass(&text_of(feature, "subclass")) else {
            continue;
        };

        if !is(feature, GeometryType::Point) {
            continue;
        }

        for &point in feature.geometry().flatten() {
            let at = point.map(f64::from);
            let rank = hash(at[0].floor() as i64, at[1].floor() as i64, i64::from(kind as u8), 31);

            push(at, streets.facing(at, rank * 360.0), rank, kind);
        }
    }

    // Benches along the pedestrian streets, and the paths through the grass of the parks and gardens, facing them
    for feature in road_features() {
        let (class, subclass) = (text_of(feature, "class"), text_of(feature, "subclass"));
        let street = class == "path" && subclass == "pedestrian";
        let path = class == "path" && (subclass == "footway" || subclass == "path");

        if !is(feature, GeometryType::Line) || !(street || path) {
            continue;
        }

        let [spacing, side] = if street { STREET_BENCHES } else { PATH_BENCHES };

        for line in feature.geometry() {
            for (k, anchor) in line_anchors(line, spacing * units).iter().enumerate() {
                if path && !in_green(&green, anchor.at) {
                    continue;
                }

                let [px, py] = anchor.at;
                let rank = hash(px.floor() as i64, py.floor() as i64, anchor.along.floor() as i64, 37);
                // Beside the line, its front toward it
                let (at, heading) = beside_line(anchor, k, side * units);

                push(at, heading, rank, Kind::Bench);
            }
        }
    }

    thinned(found, max_objects)
}
