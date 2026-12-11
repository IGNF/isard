//! The prisms a fill is drawn as over the relief (a shadow volume), the fill layers' and the vector tiles' alike: how
//! high they reach over the ground of a square (`prism_heights`), and the tables their pixels read
//! (`triangle_tables`, `fills.wgsl`'s `fill_triangles`, the vector tiles' `pixels.wgsl`): a fill's top cap cut along a
//! grid, its triangles sorted by square, each square's range of them. Made on the CPU, written into the GPU's memory as
//! tables by the layers.
//!
//! Dated: slice 15 drapes the fills on the ground and removes the prisms.

use crate::scene::pieces::Grid;
use crate::scene::shapes::{self, Mesh, Vertex};

/// Grid cells across a tile of the ground: the engines' tile mesh
const GROUND_CELLS: f64 = 16.0;
/// Metres a margin of the prisms adds, below and above what they must hold
const PRISM_MARGIN: f64 = 10.0;
/// How far a chord `length` metres long sags under a sphere of `radius`
fn sag(length: f64, radius: f64) -> f64 {
    length * length / (8.0 * radius)
}

/// Bottom and top of the prisms of a tile `size` across (Mercator) in relief (metres, exaggerated as the ground is):
/// the ground's lowest and highest altitudes over it (`ground`, before exaggeration), the bottom lowered by how far the
/// ground's chords sag under the globe (the ground drawn at most one level coarser than the tile: 16 cells across
/// twice its size) and by its skirts (5 % of a tile of its size), the top raised by how far the fills' own chords sag
/// (cut at `shapes::SQUARE`); never past the body's whole range (`whole`), which holds any ground. Tight prisms are
/// what keeps the shadow volumes cheap: their walls cover the screen in a tilted view
#[must_use]
pub fn prism_heights(ground: (f32, f32), exaggeration: f32, size: f64, radius: f64, whole: (f64, f64)) -> (f64, f64) {
    let exaggeration = f64::from(exaggeration);
    let (low, high) = (f64::from(ground.0) * exaggeration, f64::from(ground.1) * exaggeration);
    let (lo, hi) = (low.min(high), low.max(high));
    // Metres across the tile at the equator: no less anywhere else
    let metres = size * std::f64::consts::TAU * radius;
    let ground_chord = 2.0 * metres / GROUND_CELLS * std::f64::consts::SQRT_2;
    let fill_chord = metres.min(shapes::SQUARE * std::f64::consts::TAU * radius) * std::f64::consts::SQRT_2;
    let bottom = lo - sag(ground_chord, radius) - 0.05 * metres - PRISM_MARGIN;
    let top = hi + sag(fill_chord, radius) + PRISM_MARGIN;

    (bottom.max(whole.0).min(lo), top.min(whole.1).max(hi))
}

/// Texels of a triangle in the triangles' table: its three corners, its feature
const TRIANGLE_TEXELS: usize = 2;

/// The tables the pixels' features' pass reads (in relief): the top cap's triangles (`TRIANGLE_TEXELS` each: its
/// corners against their square's north-west corner as f32 bits, a, b in the first, c and its feature in the second)
/// in the cap's order, sorted by square and the painter's within one; and each square's first triangle and its end
/// (`top`: each square's first index in the cap, with the end, along `grid`)
#[must_use]
pub fn triangle_tables(mesh: &Mesh, top: &[u32], grid: &Grid) -> (Vec<[u32; 4]>, Vec<[u32; 2]>) {
    let first = top.first().copied().unwrap_or(0);
    let mut triangles = Vec::new();

    for (square, w) in (0u32..).zip(top.windows(2)) {
        let origin = grid.min + grid.corner(square);
        let cap = mesh.indices.get(w[0] as usize..w[1] as usize).unwrap_or_default();
        let corner = |i: u32| {
            let at = mesh.vertices.get(i as usize).map_or(origin, Vertex::position) - origin;

            [(at.x as f32).to_bits(), (at.y as f32).to_bits()]
        };

        triangles.extend(
            cap.as_chunks::<3>()
                .0
                .iter()
                .flat_map(|&[a, b, c]| -> [[u32; 4]; TRIANGLE_TEXELS] {
                    let feature = mesh.vertices.get(a as usize).map_or(u32::MAX, |v| v.feature);
                    let ([ax, ay], [bx, by], [cx, cy]) = (corner(a), corner(b), corner(c));

                    [[ax, ay, bx, by], [cx, cy, feature, 0]]
                }),
        );
    }

    let squares = top
        .windows(2)
        .map(|w| [(w[0] - first) / 3, (w[1] - first) / 3])
        .collect();

    (triangles, squares)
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
    }
}
