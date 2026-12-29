//! The mesh every tile of the ground is drawn as, an instance a tile (the ground's pass, the globe's base): a unit
//! square cut into `GRID` × `GRID` cells, its skirt hanging under its edges in relief, and its two corner triangles for
//! Web Mercator's plane, where a tile is flat.

/// Cells along a side of the mesh on the globe
pub const GRID: u32 = 16;

/// Index count of the full grid (`GRID² × 6`)
pub const FULL: u32 = GRID * GRID * 6;
/// The skirt: 4 × GRID border segments, two triangles each, both windings
pub const SKIRT: u32 = 4 * GRID * 12;
/// The corners' indices (the two triangles of the flat plane)
pub const CORNERS: std::ops::Range<u32> = FULL + SKIRT..FULL + SKIRT + 6;

/// The mesh of a unit square: (GRID + 1)² vertices (x, y in [0, 1]), then a copy of the border ones shifted by +2 (the
/// skirt, hanging under the tile edges in relief: it hides the cracks between tiles of different levels). Indices:
/// the full grid (`FULL`), the skirt (`SKIRT`, both windings), then the corners (`CORNERS`). Clockwise on screen, the
/// front faces
#[must_use]
pub fn mesh() -> (Vec<f32>, Vec<u32>) {
    // Vertices a side
    let side = GRID + 1;
    let mut vertices: Vec<f32> = (0..side)
        .flat_map(|j| (0..side).flat_map(move |i| [i as f32 / GRID as f32, j as f32 / GRID as f32]))
        .collect();
    let mut indices: Vec<u32> = (0..GRID)
        .flat_map(|j| {
            (0..GRID).flat_map(move |i| {
                let a = j * side + i;

                [a, a + 1, a + side, a + 1, a + side + 1, a + side]
            })
        })
        .collect();
    // The border, once around: top, right, bottom, left
    let border: Vec<u32> = (0..GRID)
        .chain((0..GRID).map(|j| j * side + GRID))
        .chain((0..GRID).map(|i| GRID * side + GRID - i))
        .chain((0..GRID).map(|j| (GRID - j) * side))
        .collect();
    let skirt = |k: usize| side * side + k as u32;

    for &b in &border {
        let (x, y) = (vertices[b as usize * 2], vertices[b as usize * 2 + 1]);

        vertices.extend_from_slice(&[x + 2.0, y + 2.0]);
    }
    for k in 0..border.len() {
        let next = (k + 1) % border.len();
        let (a, b, sa, sb) = (border[k], border[next], skirt(k), skirt(next));

        indices.extend_from_slice(&[a, b, sa, b, sb, sa, a, sa, b, b, sa, sb]);
    }

    // The corners: top left, top right, bottom left, bottom right
    let (top_right, bottom_left, bottom_right) = (GRID, side * GRID, side * side - 1);

    indices.extend_from_slice(&[0, top_right, bottom_left, top_right, bottom_right, bottom_left]);

    (vertices, indices)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_parts_end_where_the_next_begins() {
        let (vertices, indices) = mesh();
        let count = (vertices.len() / 2) as u32;

        assert_eq!(indices.len() as u32, CORNERS.end);
        assert!(indices.iter().all(|&i| i < count));
        assert_eq!(count, (GRID + 1) * (GRID + 1) + 4 * GRID);

        // The grid's triangles are of its own vertices, each of the skirt's has one of the skirt, the corners' are of
        // the unit square's four corners
        let own = (GRID + 1) * (GRID + 1);
        let (full, rest) = indices.split_at(FULL as usize);
        let (skirt, corners) = rest.split_at(SKIRT as usize);
        let is_corner = |i: u32| {
            let at = i as usize * 2;

            vertices[at..at + 2].iter().all(|side| [0.0, 1.0].contains(side))
        };

        assert!(full.iter().all(|&i| i < own));
        assert!(
            skirt
                .as_chunks::<3>()
                .0
                .iter()
                .all(|triangle| triangle.iter().any(|&i| i >= own))
        );
        assert!(corners.iter().all(|&i| i < own && is_corner(i)));
    }
}
