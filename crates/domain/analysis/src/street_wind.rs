//! The wind through a city's streets: the buildings' footprints laid on a grid of cells (`mask`), and the flow of
//! the air around them as a potential flow (`flow`), its velocity the gradient of a potential with no flow into the
//! buildings: it goes round the blocks and faster through the narrow streets, and stands still in closed courtyards.
//! There is no wake behind the buildings (a potential flow has none): what it shows is where the air can go.
//!
//! The flow is linear in the wind far away: the flows of a wind blowing to the east and of one blowing to the north
//! (each of 1 m/s) make any other one, `u` times the first plus `v` times the second. A new wind needs no new solution.

/// The cells of a `width` × `height` grid (rows from north to south) inside polygons: their rings' points in cells
/// (x east from the west edge, y south from the north edge, interleaved), `ring_start` the first point of each ring and
/// the end, `polygon_start` the first ring of each polygon and the end. Even-odd within a polygon (its holes, the
/// courtyards, stay open), any polygon over a cell fills it (a building in two tiles, twice, is still one)
#[must_use]
pub fn mask(points: &[f64], ring_start: &[u32], polygon_start: &[u32], width: usize, height: usize) -> Vec<u8> {
    let mut solid = vec![0u8; width * height];
    let ring_points = |ring: usize| -> &[f64] {
        let (Some(&first), Some(&end)) = (ring_start.get(ring), ring_start.get(ring + 1)) else {
            return &[];
        };

        points.get(first as usize * 2..end as usize * 2).unwrap_or(&[])
    };
    let mut crossings: Vec<f64> = Vec::new();

    for polygon in polygon_start.windows(2) {
        let rings: Vec<&[f64]> = (polygon[0] as usize..polygon[1] as usize).map(ring_points).collect();
        // The rows the polygon spans: the others are not looked at
        let (top, bottom) = rings
            .iter()
            .flat_map(|ring| ring.iter().skip(1).step_by(2))
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(min, max), &y| {
                (min.min(y), max.max(y))
            });

        if !(top.is_finite() && bottom.is_finite()) {
            continue;
        }

        let rows = (top.floor().max(0.0) as usize)..(bottom.ceil().clamp(0.0, height as f64) as usize);

        for row in rows {
            // The row's middle, and where the polygon's edges cross it
            let y = row as f64 + 0.5;

            crossings.clear();
            for ring in &rings {
                let n = ring.len() / 2;

                for i in 0..n {
                    let j = (i + 1) % n;
                    let (x0, y0, x1, y1) = (ring[i * 2], ring[i * 2 + 1], ring[j * 2], ring[j * 2 + 1]);

                    if (y0 <= y) != (y1 <= y) {
                        crossings.push(x0 + (y - y0) / (y1 - y0) * (x1 - x0));
                    }
                }
            }
            crossings.sort_by(f64::total_cmp);
            for pair in crossings.as_chunks::<2>().0 {
                let from = ((pair[0] - 0.5).ceil().max(0.0) as usize).min(width);
                let to = (((pair[1] - 0.5).floor() + 1.0).clamp(0.0, width as f64) as usize).max(from);

                solid[row * width + from..row * width + to].fill(1);
            }
        }
    }

    solid
}

/// The potential flow over a grid of `mask` (1: a building) for a wind of 1 m/s from the west (`east` true: towards
/// the east) or from the south (towards the north): east and north velocities in each cell (m/s), not a number in the
/// buildings. `iterations` sweeps of successive over-relaxation from the flow without buildings
#[must_use]
pub fn flow(mask: &[u8], width: usize, height: usize, east: bool, iterations: usize) -> (Vec<f32>, Vec<f32>) {
    let n = width * height;
    let solid = |i: usize| mask.get(i).is_some_and(|&m| m != 0);
    // The potential without buildings: the column (towards the east), or minus the row (towards the north)
    let mut phi: Vec<f64> = (0..n)
        .map(|i| {
            if east {
                (i % width) as f64
            } else {
                -((i / width) as f64)
            }
        })
        .collect();
    // The best over-relaxation for Laplace's equation on an open square of this size; the buildings make it approximate
    let omega = 2.0 / (1.0 + (std::f64::consts::PI / width.max(height).max(2) as f64).sin());

    for _ in 0..iterations {
        // The edges keep the wind far away; inside, each cell moves towards the mean of its open neighbours (no flow
        // through a building's wall: a closed neighbour counts as the cell itself)
        for row in 1..height.saturating_sub(1) {
            for column in 1..width.saturating_sub(1) {
                let i = row * width + column;

                if solid(i) {
                    continue;
                }

                let (mut sum, mut open) = (0.0, 0.0);

                for j in [i - 1, i + 1, i - width, i + width] {
                    if !solid(j) {
                        sum += phi[j];
                        open += 1.0;
                    }
                }
                if open > 0.0 {
                    phi[i] += omega * (sum / open - phi[i]);
                }
            }
        }
    }

    // The velocity through the face between two neighbours: none through a building's wall
    let through = |from: usize, to: usize| {
        if solid(from) || solid(to) {
            0.0
        } else {
            phi[to] - phi[from]
        }
    };
    // The velocity in the middle of a cell: the mean of its two faces', or its only face's on the grid's edge
    let slope = |i: usize, back: Option<usize>, ahead: Option<usize>| match (back, ahead) {
        (Some(b), Some(a)) => f64::midpoint(through(b, i), through(i, a)),
        (Some(b), None) => through(b, i),
        (None, Some(a)) => through(i, a),
        (None, None) => 0.0,
    };
    let mut u = vec![f32::NAN; n];
    let mut v = vec![f32::NAN; n];

    for i in (0..n).filter(|&i| !solid(i)) {
        let (row, column) = (i / width, i % width);
        let west_cell = (column > 0).then(|| i - 1);
        let east_cell = (column + 1 < width).then(|| i + 1);
        let north_cell = (row > 0).then(|| i - width);
        let south_cell = (row + 1 < height).then(|| i + width);

        u[i] = slope(i, west_cell, east_cell) as f32;
        // Rows go south: the north velocity is the potential's rise towards the row above
        v[i] = slope(i, south_cell, north_cell) as f32;
    }

    (u, v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buildings_are_laid_on_the_grid_with_their_courtyards() {
        // A block of 6 × 4 cells, a courtyard of 2 × 2 in it
        let points = [
            2.0, 2.0, 8.0, 2.0, 8.0, 6.0, 2.0, 6.0, 4.0, 3.0, 6.0, 3.0, 6.0, 5.0, 4.0, 5.0,
        ];
        let solid = mask(&points, &[0, 4, 8], &[0, 2], 10, 8);
        let at = |x: usize, y: usize| solid[y * 10 + x];

        assert_eq!(solid.iter().map(|&m| usize::from(m)).sum::<usize>(), 6 * 4 - 2 * 2);
        assert_eq!(
            (at(2, 2), at(7, 5), at(1, 2), at(8, 2), at(4, 3), at(5, 4)),
            (1, 1, 0, 0, 0, 0)
        );
        // The same block twice (from two tiles): still the same cells
        let twice = [&points[..], &points[..]].concat();

        assert_eq!(mask(&twice, &[0, 4, 8, 12, 16], &[0, 2, 4], 10, 8), solid);
    }

    #[test]
    fn the_air_goes_round_a_block_and_faster_between_two() {
        // No building: the wind as it is
        let (w, h) = (40, 30);
        let (u, v) = flow(&vec![0; w * h], w, h, true, 50);

        assert!(u.iter().all(|&x| (x - 1.0).abs() < 1e-6) && v.iter().all(|&y| y.abs() < 1e-6));

        // Two blocks with a narrow street between them, across the wind from the west
        let mut solid = vec![0u8; w * h];

        for row in 5..25 {
            for column in 18..22 {
                if !(14..16).contains(&row) {
                    solid[row * w + column] = 1;
                }
            }
        }

        let (u, v) = flow(&solid, w, h, true, 400);

        // Nothing inside the blocks; faster through the street than in the open, slowed in front of a block
        assert!(u[10 * w + 20].is_nan());
        assert!(u[14 * w + 20] > 1.3, "{}", u[14 * w + 20]);
        assert!(u[10 * w + 16] < 0.5, "{}", u[10 * w + 16]);
        // Against the wall, the mean of what comes in and of the nothing that goes through it
        assert!(u[10 * w + 17] < 0.1, "{}", u[10 * w + 17]);
        // In front of the blocks near the street: drawn into it, south above it and north below it
        assert!(
            v[12 * w + 17] < 0.0 && v[17 * w + 17] > 0.0,
            "{} {}",
            v[12 * w + 17],
            v[17 * w + 17]
        );

        // A wind from the south: the flow towards the north
        let (_, north) = flow(&vec![0; w * h], w, h, false, 10);

        assert!(north.iter().all(|&y| (y - 1.0).abs() < 1e-6));
    }
}
