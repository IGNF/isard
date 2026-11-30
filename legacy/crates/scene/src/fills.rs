//! The tables the pixels' colors and features over the relief read (`fills.wgsl`'s `fill_triangles`, the vector
//! tiles' `pixels.wgsl`): a fill's top cap cut along a grid, its triangles sorted by square, each square's range of
//! them. Made on the CPU, written into the GPU's memory as tables by the layers (a fill layer's, a vector tile's).

use isard_graphic_engine::scene::pieces::Grid;
use isard_graphic_engine::scene::shapes::{Mesh, Vertex};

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
