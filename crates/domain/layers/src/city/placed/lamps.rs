//! The street lamps of a tile: points along its streets, on one side then the other, the same each time the tile is
//! cut

use super::{
    Placed, beside_line, hash, in_tile, is, kept, layer_named, line_anchors, lon_lat, text_of, thinned, tile_metres,
};
use crate::maplibre_style::Style;
use crate::mvt::{GeometryType, TileLayer};
use isard_map::camera::tiles::TileId;
use std::collections::HashSet;

/// Metres from a street's middle to its lamps, by OpenMapTiles' class of road (none along the others: motorways,
/// paths, railways). isard's own, by eye
fn side_metres(class: &str) -> Option<f64> {
    Some(match class {
        "primary" => 8.0,
        "secondary" => 7.0,
        "tertiary" => 6.0,
        "minor" => 5.0,
        "service" => 4.0,
        _ => return None,
    })
}

/// Lamps along the lines kept by the style's layers in a tile, `spacing` metres apart along each street, every other
/// one on its other side, as far from its middle as its class says, facing the street; past `max_lamps`, thinned
/// evenly. A street in several style layers has its lamps once
#[must_use]
pub fn lamps(layers: &[TileLayer], style: &Style, tile: TileId, spacing: f64, max_lamps: usize) -> Vec<Placed> {
    // Metres across the tile at its middle: the distances in tile units
    let across = tile_metres(tile);
    let mut seen = HashSet::new();
    let mut found = Vec::new();

    for (s, layer) in style.layers.iter().enumerate() {
        let Some(data) = layer_named(layers, &layer.source_layer) else {
            continue;
        };
        let extent = f64::from(data.extent);
        let units = extent / across;

        for feature in data.features() {
            let Some(side) = side_metres(&text_of(feature, "class")) else {
                continue;
            };

            if !is(feature, GeometryType::Line)
                || seen.contains(&(&raw const *data, feature.index()))
                || !kept(style, s, feature, tile.z)
            {
                continue;
            }
            seen.insert((&raw const *data, feature.index()));

            for line in feature.geometry() {
                for (k, anchor) in line_anchors(line, spacing * units).iter().enumerate() {
                    // On one side of the street, then on the other, facing it
                    let (at, heading) = beside_line(anchor, k, side * units);

                    if !in_tile(at, extent) {
                        continue;
                    }

                    let [lon, lat] = lon_lat(tile, extent, at);
                    let rank = hash(
                        at[0].floor() as i64,
                        at[1].floor() as i64,
                        anchor.along.floor() as i64,
                        29,
                    );

                    found.push(Placed {
                        lon,
                        lat,
                        scale: 1.0,
                        heading,
                        rank,
                        kind: 0,
                    });
                }
            }
        }
    }

    thinned(found, max_lamps)
}
