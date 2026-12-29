//! The range of heights a vector tile's fills span over the relief (`prism_heights`): from below the lowest ground of
//! its square to above the highest, the ground mesh's sag between its points allowed for. The vector tiles in view are
//! chosen by it (`isard_layers::vector_tiles::drawn`).

use crate::scene::{shapes, tile_grid};

/// Metres added below and above what the range must hold
const PRISM_MARGIN: f64 = 10.0;

/// How far a chord `length` metres long sags under a sphere of `radius`
fn sag(length: f64, radius: f64) -> f64 {
    length * length / (8.0 * radius)
}

/// Bottom and top of the prisms of a tile `size` across (Mercator) in relief (metres, exaggerated as the ground is):
/// the ground's lowest and highest altitudes over it (`ground`, before exaggeration), the bottom lowered by how far the
/// ground's chords sag under the globe (the ground drawn at most one level coarser than the tile: `tile_grid::GRID`
/// cells across twice its size) and by its skirts (5 % of a tile of its size), the top raised by how far the fills' own
/// chords sag (cut at `shapes::SQUARE`); never past the body's whole range (`whole`),
/// which holds any ground, the top's chords over it
#[must_use]
pub fn prism_heights(ground: (f32, f32), exaggeration: f32, size: f64, radius: f64, whole: (f64, f64)) -> (f64, f64) {
    let exaggeration = f64::from(exaggeration);
    let (low, high) = (f64::from(ground.0) * exaggeration, f64::from(ground.1) * exaggeration);
    let (lo, hi) = (low.min(high), low.max(high));
    // Metres across the tile at the equator: no less anywhere else
    let metres = size * std::f64::consts::TAU * radius;
    let ground_chord = 2.0 * metres / f64::from(tile_grid::GRID) * std::f64::consts::SQRT_2;
    let fill_chord = metres.min(shapes::SQUARE * std::f64::consts::TAU * radius) * std::f64::consts::SQRT_2;
    let bottom = lo - sag(ground_chord, radius) - 0.05 * metres - PRISM_MARGIN;
    let top = hi + sag(fill_chord, radius) + PRISM_MARGIN;

    (
        bottom.max(whole.0).min(lo),
        top.min(whole.1 + sag(fill_chord, radius)).max(hi),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prisms_hold_the_ground_of_their_tile_and_no_more() {
        let radius = 6_378_137.0;
        let whole = (-3250.0, 9400.0);
        // A tile of level 14 over Paris: 30 to 130 m
        let (bottom, top) = prism_heights((30.0, 130.0), 1.0, 1.0 / 16384.0, radius, whole);

        assert!(bottom < 30.0 && bottom > -200.0, "{bottom}");
        assert!(top > 130.0 && top < 150.0, "{top}");
        // Exaggerated as the ground is
        let (b2, t2) = prism_heights((30.0, 130.0), 2.0, 1.0 / 16384.0, radius, whole);

        assert!(b2 < 60.0 && t2 > 260.0);
        // A tile of level 3: the ground's chords sag past the body's whole range, held to it; the fills' chords cut at
        // `shapes::SQUARE` sag some 4 km
        let (b3, t3) = prism_heights((0.0, 100.0), 1.0, 1.0 / 8.0, radius, whole);

        assert_eq!(b3, -3250.0);
        assert!(t3 > 3000.0 && t3 < 5000.0, "{t3}");
        // A tile of level 8 over the Himalaya: its cap's chords sag, still over Everest
        let size = 1.0 / 256.0;
        let (_, t8) = prism_heights((3000.0, 8849.0), 1.0, size, radius, whole);
        let chord = size * std::f64::consts::TAU * radius * std::f64::consts::SQRT_2;

        assert!(t8 - sag(chord, radius) > 8849.0, "{t8}");
    }
}
