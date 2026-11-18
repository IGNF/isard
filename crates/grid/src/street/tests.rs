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
