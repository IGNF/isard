//! The trees of a tile: points scattered over the woods and lawns of its polygons on a jittered grid, broadleaved or
//! conifers as the wood's data says, the same each time the tile is cut

use super::models::{BROADLEAVED_METRES, CONIFER_METRES};
use super::{Placed, hash, in_tile, is, kept, layer_named, lon_lat, positive, tile_metres, turned};
use crate::city::in_rings;
use crate::city::models::Instance;
use crate::maplibre_style::Style;
use crate::mvt::{self, GeometryType, TileFeature, TileLayer, Value};
use isard_map::camera::tiles::TileId;

/// Whether a style layer is OpenMapTiles' grass (the lawns of parks and gardens among it)
fn is_grass(source_layer: &str, id: &str) -> bool {
    source_layer == "landcover" && id.to_lowercase().contains("grass")
}

/// Whether trees grow on a style layer of type `kind` by default: the woods and forests of the style's fills
/// (OpenMapTiles' `landcover` wood, PLAN IGN's forests) and the grass of its parks and gardens; not the wooded relief of
/// PLAN IGN, which repeats its forests, nor OpenMapTiles' `park` layer (protected areas and historic sites: a river's
/// banks among them)
#[must_use]
pub fn is_woodland(kind: &str, source_layer: &str, id: &str) -> bool {
    let named = id.to_lowercase();

    kind == "fill"
        && source_layer != "oro_relief"
        && (["wood", "forest", "forêt", "foret"].iter().any(|w| named.contains(w)) || is_grass(source_layer, id))
}

/// The default spacing of the trees of a style layer (metres): close in woods and forests, apart on grass
#[must_use]
pub fn default_spacing(source_layer: &str, id: &str) -> f64 {
    if is_grass(source_layer, id) { 25.0 } else { 9.0 }
}

/// The instances of trees standing at `points` (longitude, latitude), each of feature `features[i]` (which turns it,
/// the same each time) and `heights[i]` metres high, all broadleaved or all conifers: their model scaled to their
/// height
#[must_use]
pub fn standing(points: &[[f64; 2]], features: &[u32], heights: &[f64], conifer: bool) -> Vec<Instance> {
    let metres = if conifer { CONIFER_METRES } else { BROADLEAVED_METRES };

    points
        .iter()
        .zip(features)
        .zip(heights)
        .map(|((&[lon, lat], &feature), height)| Instance {
            lon,
            lat,
            altitude: 0.0,
            heading: turned(f64::from(feature)),
            pitch: 0.0,
            roll: 0.0,
            scale: height / metres,
        })
        .collect()
}

/// The share of conifers in a wood from its properties: OpenStreetMap's `leaf_type` (needleleaved, broadleaved,
/// mixed), PLAN IGN's `nature` (« conifères », « feuillus », « mixte »); without them, OpenMapTiles' forests a third
/// conifers and its other woods some, the grass of parks none
#[must_use]
pub fn conifer_share(feature: TileFeature<'_>) -> f64 {
    let text = |key| feature.property(key).and_then(Value::string);
    let leaf = text("leaf_type");
    let nature = text("nature").unwrap_or_default().to_lowercase();

    if leaf == Some("needleleaved") || nature.contains("conif") {
        1.0
    } else if leaf == Some("broadleaved") || nature.contains("feuillu") {
        0.0
    } else if leaf == Some("mixed") || nature.contains("mixte") {
        0.5
    } else if text("class") == Some("wood") {
        // Of a wood that does not say: isard's own shares, no inventory gives them
        if text("subclass") == Some("forest") { 0.35 } else { 0.15 }
    } else {
        0.0
    }
}

/// A point scattered over a polygon: where (tile units), and a number in [0, 1) for its size and heading
type Scattered = ([f64; 2], f64);

/// Points scattered over a polygon (its rings, tile units) on a jittered grid of `spacing` tile units, the grid and the
/// jitter fixed by the tile: the same trees whenever the tile is cut again, none twice across tiles (the points past
/// the tile's edge left to its neighbour). Past `max_cells` cells over the polygon (a tile of a coarse level), the
/// cells grow until they are no more
#[must_use]
pub fn scatter(rings: &[&[[i32; 2]]], extent: f64, spacing: f64, tile: TileId, max_cells: f64) -> Vec<Scattered> {
    let outer = rings.first().copied().unwrap_or_default();
    let [x0, y0, x1, y1] = crate::city::box_of(outer);
    let (x0, y0, x1, y1) = (x0.max(0.0), y0.max(0.0), x1.min(extent), y1.min(extent));

    if !positive(spacing) || x0 >= x1 || y0 >= y1 {
        return Vec::new();
    }

    let cells = ((x1 - x0) / spacing) * ((y1 - y0) / spacing);
    let cell = if cells > max_cells {
        spacing * (cells / max_cells).sqrt()
    } else {
        spacing
    };
    let (cx0, cx1) = ((x0 / cell).floor() as i64, (x1 / cell).ceil() as i64);
    let (cy0, cy1) = ((y0 / cell).floor() as i64, (y1 / cell).ceil() as i64);
    // The multipliers of known hashes (FNV, MurmurHash2, MurmurHash3), here only to tell the tiles apart
    let seed = i64::from(
        (u32::from(tile.z) + 1).wrapping_mul(0x0100_0193)
            ^ tile.x.wrapping_mul(0x5bd1_e995)
            ^ tile.y.wrapping_mul(0x1b87_3593),
    );
    let mut out = Vec::new();

    for cy in cy0..cy1 {
        for cx in cx0..cx1 {
            let px = (cx as f64 + hash(seed, cx, cy, 1)) * cell;
            let py = (cy as f64 + hash(seed, cx, cy, 2)) * cell;

            if in_tile([px, py], extent) && in_rings(rings.iter().copied(), [px, py]) {
                out.push(([px, py], hash(seed, cx, cy, 3)));
            }
        }
    }

    out
}

/// The integer a tree's number in [0, 1) hashes to
fn number_of(k: f64) -> i64 {
    (k * 2f64.powi(31)).floor() as i64
}

/// The trees over the polygons kept by the style's layers in a tile (`spacing[s]` metres apart in style layer `s`, 0:
/// none), scale 0.75 to 1.25, kind 1 a conifer (as many as its wood's `conifer_share`), else 0; past `max_trees`,
/// thinned evenly. A wood in several style layers (a color and a pattern) has its trees once
#[must_use]
pub fn trees(layers: &[TileLayer], style: &Style, tile: TileId, spacing: &[f64], max_trees: usize) -> Vec<Placed> {
    // Metres across the tile at its middle: the cells in tile units
    let across = tile_metres(tile);
    let mut seen = std::collections::HashSet::new();
    let mut found: Vec<(Scattered, f64, f64)> = Vec::new();

    for (s, layer) in style.layers.iter().enumerate() {
        let metres = spacing.get(s).copied().unwrap_or_default();
        let Some(data) = layer_named(layers, &layer.source_layer) else {
            continue;
        };

        if !positive(metres) {
            continue;
        }

        let extent = f64::from(data.extent);
        let cell = metres / across * extent;

        for feature in data.features() {
            if !is(feature, GeometryType::Polygon)
                || seen.contains(&(&raw const *data, feature.index()))
                || !kept(style, s, feature, tile.z)
            {
                continue;
            }
            seen.insert((&raw const *data, feature.index()));

            let conifers = conifer_share(feature);

            for rings in mvt::polygons(feature.geometry()) {
                for point in scatter(&rings, extent, cell, tile, max_trees as f64 * 4.0) {
                    found.push((point, extent, conifers));
                }
            }
        }
    }

    // Too many: one in so many kept, the same ones each time
    let keep = if found.len() > max_trees {
        max_trees as f64 / found.len() as f64
    } else {
        1.0
    };
    let (z, x, y) = (i64::from(tile.z), i64::from(tile.x), i64::from(tile.y));

    found
        .into_iter()
        .filter(|((_, k), _, _)| keep >= 1.0 || hash(number_of(*k), z, x, y) < keep)
        .map(|((at, k), extent, conifers)| {
            let [lon, lat] = lon_lat(tile, extent, at);
            // Any fixed numbers, others for the rank below: the two draws are independent
            let conifer = hash(number_of(k), 3, 5, 17) < conifers;

            Placed {
                lon,
                lat,
                scale: 0.75 + 0.5 * k,
                heading: turned(k),
                rank: hash(number_of(k), 7, 11, 13),
                kind: u8::from(conifer),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mvt::writer::LayerWriter;

    #[test]
    fn woods_and_grass_grow_trees_by_default_closer_in_woods() {
        assert!(is_woodland("fill", "landcover", "landcover_wood"));
        assert!(is_woodland("fill", "occupation_sol", "Forêt fermée"));
        assert!(is_woodland("fill", "landcover", "landcover-grass"));
        assert!(!is_woodland("fill", "oro_relief", "relief forêt"));
        assert!(!is_woodland("line", "landcover", "landcover_wood"));
        assert!(!is_woodland("fill", "park", "park"));
        assert_eq!(default_spacing("landcover", "landcover-grass"), 25.0);
        assert_eq!(default_spacing("landcover", "landcover_wood"), 9.0);
    }

    #[test]
    fn standing_trees_are_scaled_to_their_height() {
        let trees = standing(&[[2.35, 48.85]], &[3], &[22.0], true);

        assert_eq!(trees[0].scale, 2.0);
        assert_eq!(trees[0].heading, turned(3.0));
    }

    /// The trees every 25 m over the wood of the tile (15, 16600, 11270), its one polygon of `rings`
    fn wood(rings: &[Vec<[i32; 2]>]) -> Vec<Placed> {
        wood_in(
            r##"[{ "id": "wood", "type": "fill", "source-layer": "landcover", "paint": { "fill-color": "#0a0" } }]"##,
            rings,
        )
    }

    /// The same under the layers of `style`
    fn wood_in(style: &str, rings: &[Vec<[i32; 2]>]) -> Vec<Placed> {
        let style = Style::parse(style).expect("a style");
        let mut writer = LayerWriter::default();
        let mut tile = Vec::new();

        writer.feature(None, GeometryType::Polygon, std::iter::empty(), rings);
        writer.finish("landcover", 4096, &mut tile);

        let layers = mvt::decode(&tile, |_| true).expect("a tile");

        trees(
            &layers,
            &style,
            TileId {
                z: 15,
                x: 16_600,
                y: 11_270,
            },
            &vec![25.0; style.layers.len()],
            5000,
        )
    }

    #[test]
    fn a_wood_two_layers_draw_has_its_trees_once() {
        let rings = [vec![[0, 0], [4096, 0], [4096, 4096], [0, 4096]]];
        let twice = wood_in(
            r##"[{ "id": "wood", "type": "fill", "source-layer": "landcover", "paint": { "fill-color": "#0a0" } },
                { "id": "wood-pattern", "type": "fill", "source-layer": "landcover", "paint": { "fill-color": "#0b0" } }]"##,
            &rings,
        );

        let once = wood(&rings).len();

        assert!(once > 0);
        assert_eq!(twice.len(), once);
    }

    #[test]
    fn a_wood_whose_rings_turn_the_other_way_grows_the_same_trees_none_in_its_clearing() {
        let square = |a: i32, b: i32| vec![[a, a], [b, a], [b, b], [a, b]];
        let turned = |mut ring: Vec<[i32; 2]>| {
            ring.reverse();

            ring
        };
        let whole = wood(&[square(0, 4096)]);
        let with_clearing = wood(&[square(0, 4096), turned(square(1000, 3000))]);

        assert!(!with_clearing.is_empty() && with_clearing.len() < whole.len());
        assert_eq!(wood(&[turned(square(0, 4096)), square(1000, 3000)]), with_clearing);
    }
}
