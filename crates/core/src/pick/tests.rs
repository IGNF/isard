use super::*;

#[test]
fn the_nearest_hit_within_the_radius_wins() {
    // A 3 × 3 block from (10, 20), the cursor in its middle
    let mut pixels = vec![0u8; 9 * 4];

    // A corner (distance² 2) and the pixel right of the cursor (distance² 1)
    pixels[0..4].copy_from_slice(&[1, 0, 0, 1]);
    pixels[5 * 4..6 * 4].copy_from_slice(&[2, 0, 0, 1]);
    assert_eq!(nearest(&pixels, (10, 20, 3, 3), (11, 21), 1), Some([2, 0, 0, 1]));
    // Radius 0: the cursor's pixel only, empty
    assert_eq!(nearest(&pixels, (10, 20, 3, 3), (11, 21), 0), None);

    let block = Block {
        x0: 10,
        y0: 20,
        width: 3,
        height: 3,
        cursor: (11, 21),
        radius: 1,
    };

    // Feature 2 (id 2 = index 1) of the first layer drawn
    assert_eq!(block.hit(&pixels, &[7, 9]), Some((7, 1)));
    assert_eq!(block.bytes(), 36);
    // An ordinal past the layers drawn: no hit
    pixels[5 * 4 + 3] = 5;
    assert_eq!(block.hit(&pixels, &[7, 9]), None);
}

#[test]
fn the_radius_stays_within_the_canvas() {
    let size = (300, 200);

    assert_eq!(block_around((10, 20), 2.0, size), ((8, 18, 5, 5), 2));
    // Clipped at the edges of the canvas
    assert_eq!(block_around((0, 199), 3.0, size), ((0, 196, 4, 4), 3));
    // Infinite, huge, negative or not a number: at most the diagonal, the block the canvas at most
    for radius in [f64::INFINITY, 1e12, 50_000.0] {
        let ((x0, y0, w, h), r) = block_around((150, 100), radius, size);

        assert_eq!((x0, y0, w, h, r), (0, 0, 300, 200, 361), "{radius}");
    }
    assert_eq!(block_around((10, 20), f64::NAN, size), ((10, 20, 1, 1), 0));
    assert_eq!(block_around((10, 20), -4.0, size), ((10, 20, 1, 1), 0));

    // A radius whose square is past i32 still finds the pixel
    let mut pixels = vec![0u8; 4];

    pixels[3] = 1;
    assert_eq!(
        nearest(&pixels, (0, 0, 1, 1), (40_000, 40_000), 60_000),
        Some([0, 0, 0, 1])
    );
    assert_eq!(nearest(&pixels, (0, 0, 1, 1), (40_000, 40_000), 50_000), None);
}
