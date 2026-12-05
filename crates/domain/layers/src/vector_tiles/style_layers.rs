//! A vector layer's style layers (its sublayers) in its tiles: how far each moves along the ground at the frame's zoom
//! (`*-translate`), where its patterns are anchored, and the ranges of each sublayer's features and parts in a tile.

use glam::DVec2;
use isard_data::style::layer::LayerAtZoom;

/// CSS pixels across a tile at zoom 0: the world
const TILE_SIZE: f64 = 512.0;

/// A vector (x, y) turned by `degrees` (clockwise on a screen whose y runs down)
fn rotate((x, y): (f64, f64), degrees: f64) -> (f64, f64) {
    let (sin, cos) = degrees.to_radians().sin_cos();

    (x * cos - y * sin, x * sin + y * cos)
}

/// The translation of `layer` on the ground (Mercator, east and south), its geometry moved in its tiles as
/// `MapLibre`'s: CSS pixels at the camera's `zoom`, in the map's frame, or on the screen of a camera turned by
/// `bearing` (degrees) when anchored to the viewport
#[must_use]
pub fn ground_translation(layer: &LayerAtZoom, zoom: f64, bearing: f64) -> DVec2 {
    let [x, y] = layer.translate.map(f64::from);
    // Anchored to the viewport: the screen's vector back in the map's frame (east, south)
    let (x, y) = if layer.translate_viewport {
        rotate((x, y), bearing)
    } else {
        (x, y)
    };

    DVec2::new(x, y) / (TILE_SIZE * 2f64.powf(zoom))
}

/// Where a point `m` of the ground (Mercator) was before `layer`'s translation, as the picking on the CPU tests it
#[must_use]
pub fn untranslated(layer: &LayerAtZoom, m: DVec2, zoom: f64, bearing: f64) -> DVec2 {
    m - ground_translation(layer, zoom, bearing)
}

/// A point (Mercator) in CSS pixels of the world at the `whole` zoom and at the next, worked out in f64 (modulo 65536:
/// exact in a shader's f32): where the patterns are anchored
#[must_use]
pub fn pattern_origin(m: DVec2, whole: f64) -> [f32; 4] {
    let at = |zoom: f64| (m * TILE_SIZE * 2f64.powf(zoom)) % 65536.0;
    let (a, b) = (at(whole), at(whole + 1.0));

    [a.x as f32, a.y as f32, b.x as f32, b.y as f32]
}

/// Per sublayer, its features (first, end) from the sublayer of each feature (those of a sublayer come together, after
/// the sublayer before's); a sublayer with none: (0, 0)
#[must_use]
pub fn feature_ranges(sublayer: &[u16]) -> Vec<(u32, u32)> {
    let count = sublayer.iter().map(|&s| usize::from(s) + 1).max().unwrap_or(0);
    let mut ranges = vec![(u32::MAX, 0); count];

    for (feature, &s) in sublayer.iter().enumerate() {
        let (first, end) = &mut ranges[usize::from(s)];

        *first = (*first).min(feature as u32);
        *end = (*end).max(feature as u32 + 1);
    }

    ranges.into_iter().map(|r| if r.1 > 0 { r } else { (0, 0) }).collect()
}

/// Pairs of numbers read as `N` ranges (first, end) each: the ranges of each sublayer as the page sends them (the
/// engines clamp them to what they index)
#[must_use]
pub fn ranges<const N: usize>(numbers: &[u32]) -> Vec<[(u32, u32); N]> {
    numbers
        .chunks_exact(2 * N)
        .map(|c| std::array::from_fn(|k| (c[2 * k], c[2 * k + 1])))
        .collect()
}

/// A range (first, end) clamped to `len`, never backwards
#[must_use]
pub fn clamp_range((first, end): (u32, u32), len: u32) -> (u32, u32) {
    let first = first.min(len);

    (first, end.min(len).max(first))
}

#[cfg(test)]
mod tests {
    use super::*;
    use isard_data::style::layer::{Kind, LayerRule, ZoomCurve};

    fn translated(x: f32, translate_viewport: bool) -> LayerAtZoom {
        LayerRule {
            translate: [ZoomCurve::constant(x), ZoomCurve::constant(0.0)],
            translate_viewport,
            ..LayerRule::new(Kind::Fill)
        }
        .at(0.0)
    }

    #[test]
    fn the_picking_undoes_a_translation_where_it_was_drawn() {
        let m = DVec2::new(0.5, 0.5);
        // 512 CSS pixels at zoom 0: the whole world
        let close = |a: DVec2, b: DVec2| (a - b).length() < 1e-12;

        // Anchored to the map: east by 128 pixels, whatever the bearing
        let map = translated(128.0, false);

        assert!(close(untranslated(&map, m, 0.0, 90.0), DVec2::new(0.25, 0.5)));
        // Anchored to the viewport: right on the screen, south once the camera looks east (bearing 90)
        let viewport = translated(128.0, true);

        assert!(close(untranslated(&viewport, m, 0.0, 0.0), DVec2::new(0.25, 0.5)));
        assert!(close(untranslated(&viewport, m, 0.0, 90.0), DVec2::new(0.5, 0.25)));
        // Half as far in Mercator one zoom in
        assert!(close(untranslated(&map, m, 1.0, 0.0), DVec2::new(0.375, 0.5)));
    }

    #[test]
    fn each_sublayer_has_its_features() {
        // Sublayer 0: two features, 1: none, 2: three
        assert_eq!(feature_ranges(&[0, 0, 2, 2, 2]), [(0, 2), (0, 0), (2, 5)]);
        assert_eq!(feature_ranges(&[]), []);
        assert_eq!(clamp_range((5, 9), 7), (5, 7));
        assert_eq!(clamp_range((9, 3), 7), (7, 7));
    }
}
