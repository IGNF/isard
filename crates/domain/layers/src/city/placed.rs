//! Things placed in a vector tile from its data: trees over its woods and lawns (`trees`), street lamps along its
//! streets (`lamps`), street furniture at its points of interest and benches along its paths (`furniture`). Each is a
//! `Placed` (where, how big, which way, its rank, its kind), the same ones each time the tile is cut, never twice
//! across tiles: an instance of its kind's model (`models`), not a mesh of its own.

pub mod furniture;
pub mod lamps;
pub mod layer;
pub mod models;
pub mod trees;

use crate::maplibre_style::Style;
use crate::maplibre_style::expression::{Context, Name, Properties};
use crate::maplibre_style::value::Value;
use crate::mvt::{GeometryType, TileFeature, TileLayer};
use glam::DVec2;
use isard_geodesy::body::Body;
use isard_map::camera::tiles::TileId;
use std::f64::consts::PI;

/// A thing placed in a tile
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    /// Degrees
    pub lon: f64,
    /// Degrees
    pub lat: f64,
    /// Size factor of its model (1: the model's own size)
    pub scale: f64,
    /// Degrees, clockwise from the north
    pub heading: f64,
    /// In [0, 1): far from the view, the layer keeps the lowest ranks only
    pub rank: f64,
    /// Its model among those of its layer (a tree: 0 broadleaved, 1 conifer; furniture: `furniture::Kind`)
    pub kind: u8,
}

/// Metres across tile `tile` at its middle row: the tile's units of distance in metres. On the Earth: the things placed
/// are those of `OpenStreetMap`'s tiles
#[must_use]
pub fn tile_metres(tile: TileId) -> f64 {
    let n = f64::from(tile.z).exp2();
    let y = (f64::from(tile.y) + 0.5) / n;

    Body::EARTH.circumference() * (PI * (1.0 - 2.0 * y)).sinh().atan().cos() / n
}

/// Longitude and latitude (degrees) of a point of tile `tile`, in its units (`extent` across)
#[must_use]
pub fn lon_lat(tile: TileId, extent: f64, [px, py]: [f64; 2]) -> [f64; 2] {
    let n = f64::from(tile.z).exp2();
    let m = DVec2::new(
        (f64::from(tile.x) + px / extent) / n,
        (f64::from(tile.y) + py / extent) / n,
    );

    isard_geodesy::crs::lon_lat(m).to_array()
}

/// A number in [0, 1) from four integers, the same for the same ones: where a tree stands in its cell, its size, a
/// thing's rank. The integers wrap to 32 bits. The constants are mixers' (`MurmurHash3`'s and `xxHash`'s among them),
/// put together here: any good mix would do
#[must_use]
pub fn hash(a: i64, b: i64, c: i64, d: i64) -> f64 {
    let [a, b, c, d] = [a, b, c, d].map(|v| v as u32);
    let mut h = (a ^ 0x9e37_79b9).wrapping_mul(0x85eb_ca6b) ^ (b ^ 0xc2b2_ae35).wrapping_mul(0x27d4_eb2f);

    h = (h ^ (h >> 15) ^ c.wrapping_mul(0x1656_67b1)).wrapping_mul(0x2c1b_3c6d);
    h = (h ^ (h >> 13) ^ d.wrapping_mul(0x297a_2d39)).wrapping_mul(0x297a_2d39);

    f64::from(h ^ (h >> 16)) / 2f64.powi(32)
}

/// A heading for a number, the same each time, near numbers turned far apart (7919, a prime)
#[must_use]
pub fn turned(n: f64) -> f64 {
    (n * 7919.0) % 360.0
}

/// Things placed, past `max` thinned evenly by their rank: one in so many kept, the same ones each time
#[must_use]
pub fn thinned(found: Vec<Placed>, max: usize) -> Vec<Placed> {
    if found.len() <= max {
        return found;
    }

    let keep = max as f64 / found.len() as f64;

    found.into_iter().filter(|p| p.rank < keep).collect()
}

/// A point along a line, every so many tile units: where it is, the segment it lies on, how far along the line
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Anchor {
    /// Tile units
    pub at: [f64; 2],
    /// The segment's start and end
    pub segment: [[f64; 2]; 2],
    /// Tile units from the line's start
    pub along: f64,
}

/// Points every `spacing` along a line (tile units), the first half a spacing from its start (or half its length,
/// shorter)
#[must_use]
pub fn line_anchors(line: &[[i32; 2]], spacing: f64) -> Vec<Anchor> {
    let points: Vec<[f64; 2]> = line.iter().map(|p| p.map(f64::from)).collect();
    let length: f64 = points
        .windows(2)
        .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
        .sum();
    let mut out = Vec::new();

    if !positive(length) || !positive(spacing) {
        return out;
    }

    let mut next = (spacing / 2.0).min(length / 2.0);
    let mut walked = 0.0;

    for w in points.windows(2) {
        let ([ax, ay], [bx, by]) = (w[0], w[1]);
        let d = (bx - ax).hypot(by - ay);

        while d > 0.0 && next <= walked + d {
            let t = (next - walked) / d;

            out.push(Anchor {
                at: [ax + (bx - ax) * t, ay + (by - ay) * t],
                segment: [w[0], w[1]],
                along: next,
            });
            next += spacing;
        }
        walked += d;
    }

    out
}

/// A point `offset` tile units beside its line, on one side for an even `k`, the other for an odd one, and its heading
/// facing the line (degrees)
#[must_use]
pub fn beside_line(anchor: &Anchor, k: usize, offset: f64) -> ([f64; 2], f64) {
    let [[ax, ay], [bx, by]] = anchor.segment;
    let length = match (bx - ax).hypot(by - ay) {
        0.0 => 1.0,
        l => l,
    };
    let sign = if k.is_multiple_of(2) { 1.0 } else { -1.0 };
    let (nx, ny) = (-(by - ay) / length * sign, (bx - ax) / length * sign);
    let [px, py] = anchor.at;

    ([px + nx * offset, py + ny * offset], (-nx).atan2(ny) * 180.0 / PI)
}

/// Whether a number is above 0 (not NaN)
fn positive(v: f64) -> bool {
    v > 0.0
}

/// Whether a point lies in a tile of `extent` units (its edges past it left to the neighbours)
fn in_tile([px, py]: [f64; 2], extent: f64) -> bool {
    px >= 0.0 && py >= 0.0 && px < extent && py < extent
}

/// A feature's properties as a style's expressions read them
struct FeatureProperties<'a> {
    feature: TileFeature<'a>,
}

impl Properties for FeatureProperties<'_> {
    fn get(&self, name: &Name) -> Option<Value<'_>> {
        self.feature.property(&name.text).map(Value::from)
    }

    fn get_text(&self, name: &str) -> Option<Value<'_>> {
        self.feature.property(name).map(Value::from)
    }
}

/// Whether style layer `layer` of `style` keeps a feature, at the tile's level
fn kept(style: &Style, layer: usize, feature: TileFeature<'_>, z: u8) -> bool {
    let properties = FeatureProperties { feature };
    let ctx = Context {
        zoom: f64::from(z),
        geometry_type: feature.geometry_type(),
        id: feature.id().map(|id| id as f64),
        properties: &properties,
    };

    style.layers[layer].filter.holds(&ctx)
}

/// A feature's property as text, "undefined" without
fn text_of(feature: TileFeature<'_>, key: &str) -> String {
    use crate::mvt::Value as V;

    match feature.property(key) {
        Some(V::String(s)) => s.to_owned(),
        Some(V::Number(n)) => n.to_string(),
        Some(V::Bool(b)) => b.to_string(),
        None => "undefined".to_owned(),
    }
}

/// The layer named `name` of a tile
fn layer_named<'a>(layers: &'a [TileLayer], name: &str) -> Option<&'a TileLayer> {
    layers.iter().find(|l| l.name == name)
}

/// Whether a feature is of type `kind`
fn is(feature: TileFeature<'_>, kind: GeometryType) -> bool {
    feature.geometry_type() == kind
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_is_the_same_for_the_same_integers_and_in_the_unit_interval() {
        let h = hash(1, 2, 3, 4);

        assert_eq!(h, hash(1, 2, 3, 4));
        assert!((0.0..1.0).contains(&h));
        assert_ne!(h, hash(1, 2, 3, 5));
        assert!((0.0..1.0).contains(&hash(-5, i64::from(u32::MAX), 0, 0)));
    }

    #[test]
    fn anchors_every_spacing_from_half_a_spacing_on() {
        let anchors = line_anchors(&[[0, 0], [100, 0]], 30.0);
        let along: Vec<f64> = anchors.iter().map(|a| a.along).collect();

        assert_eq!(along, [15.0, 45.0, 75.0]);
        // South of the line (y down), facing north toward it
        assert_eq!(beside_line(&anchors[0], 0, 5.0), ([15.0, 5.0], 0.0));
        assert_eq!(beside_line(&anchors[1], 1, 5.0).0, [45.0, -5.0]);
    }

    #[test]
    fn thinned_keeps_the_lowest_ranks_past_the_most() {
        let at = |rank| Placed {
            lon: 0.0,
            lat: 0.0,
            scale: 1.0,
            heading: 0.0,
            rank,
            kind: 0,
        };
        let found = vec![at(0.1), at(0.6), at(0.3), at(0.9)];

        assert_eq!(thinned(found.clone(), 4).len(), 4);
        assert_eq!(thinned(found, 2), [at(0.1), at(0.3)]);
    }
}
