use super::*;

#[test]
fn depth_round_trips_through_the_packing() {
    // The shader's packing, in f64
    let pack = |z: f64| {
        let e = [z, z * 255.0, z * 65025.0].map(f64::fract);
        let r = e[0] - e[1] / 255.0;
        let g = e[1] - e[2] / 255.0;

        [r, g, e[2], 1.0].map(|c| (c * 255.0).round() as u8)
    };

    for z in [0.0, 0.25, 0.5, 0.731, 0.999] {
        assert!((unpack_depth(pack(z)) - z).abs() < 1e-5, "{z}");
    }
    assert_eq!(unpack_depth([0, 0, 0, 255]), 0.0);
}

#[test]
fn urls_fill_the_template() {
    let t = TileId::new(3, 4, 2);

    assert_eq!(
        tile_url("https://t/{z}/{x}/{y}.png", t, &Body::EARTH),
        "https://t/3/4/2.png"
    );

    // The whole world at level 0: EPSG:3857 on the Earth, as written before the bodies
    let b = bbox(TileId::new(0, 0, 0), &Body::EARTH);

    assert_eq!(
        b,
        "-20037508.342789244,-20037508.342789244,20037508.342789244,20037508.342789244"
    );

    let v: Vec<f64> = bbox(t, &Body::EARTH).split(',').map(|s| s.parse().unwrap()).collect();

    assert!(v[0] < v[2] && v[1] < v[3]);

    // The Moon's Mercator metres: its half circumference
    let moon: Vec<f64> = bbox(TileId::new(1, 1, 0), &Body::MOON)
        .split(',')
        .map(|s| s.parse().unwrap())
        .collect();
    let half = std::f64::consts::PI * 1_737_400.0;

    assert!(moon[0].abs() < 1e-6 && moon[1].abs() < 1e-6, "{moon:?}");
    assert!(
        (moon[2] - half).abs() < 1e-6 && (moon[3] - half).abs() < 1e-6,
        "{moon:?}"
    );
}

#[test]
fn subsampling_averages_blocks() {
    let size = TILE as usize;
    let heights: Vec<f32> = (0..size * size).map(|k| (k % size / 8) as f32).collect();
    let s = subsample(&heights);

    assert_eq!(s.len(), CPU_HEIGHTS * CPU_HEIGHTS);
    // Columns of 8 pixels of the same value: each block keeps it
    assert_eq!(s[0], 0.0);
    assert_eq!(s[5], 5.0);
    assert_eq!(s[CPU_HEIGHTS + 7], 7.0);
}

#[test]
fn the_coarse_copy_keeps_the_lowest_and_highest_of_each_block() {
    let size = TILE as usize;
    // A single peak and a single pit, which the means smooth out
    let mut heights = vec![100f32; size * size];

    heights[3 * size + 5] = 900.0;
    heights[200 * size + 250] = -20.0;

    let c = coarse(&heights);

    assert_eq!(c.ranges.len(), RANGE_CELLS * RANGE_CELLS);
    assert_eq!(c.ranges[0], [100.0, 900.0]);
    assert_eq!(c.ranges[6 * RANGE_CELLS + 7], [-20.0, 100.0]);
    assert_eq!(c.ranges[1], [100.0, 100.0]);
    assert!(c.heights[0] < 900.0);
}
