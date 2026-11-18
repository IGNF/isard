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
fn the_geoid_only_when_asked_and_on_the_earth() {
    assert!(!terrain_geoid(None, &Body::EARTH));
    assert!(terrain_geoid(Some(true), &Body::EARTH));
    assert!(!terrain_geoid(Some(false), &Body::EARTH));
    assert!(!terrain_geoid(Some(true), &Body::MOON));
    assert!(!terrain_geoid(Some(true), &Body::MARS));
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
fn no_data_takes_the_nearest_altitude_served() {
    let size = TILE as usize;
    let below = no_data(&Body::EARTH);

    assert_eq!(below, -1250.0);

    // Served on the west half only, a slope rising east to 1254 m at its edge; past it, a pixel mixed with the
    // server's no-data (a pit)
    let mut h: Vec<f32> = (0..size * size)
        .map(|k| match k % size {
            i if i < 128 => 1000.0 + 2.0 * i as f32,
            128 => -700.0,
            _ => -99_999.0,
        })
        .collect();

    mark_no_data(&mut h, below);
    // The band along the edge marked, the pit with it
    assert!(h[127].is_nan() && h[128].is_nan() && !h[126].is_nan());
    fill_no_data(&mut h, TileId::new(10, 0, 0), None);
    // The ground goes on at the altitude of the edge: no pit, no wall
    assert_eq!(h[200], h[126]);
    assert!(h.iter().all(|&v| (1000.0..=1254.0).contains(&v)));

    // Nothing served and no ancestor: 0
    let mut all = vec![-99_999.0; size * size];

    mark_no_data(&mut all, below);
    fill_no_data(&mut all, TileId::new(0, 0, 0), None);
    assert!(all.iter().all(|&v| v == 0.0));
}

#[test]
fn a_tile_not_served_takes_its_ancestor() {
    // Outside the coverage: the altitudes of its parent there (a slope rising east)
    let tile = TileId::new(3, 2, 2);
    let parent = tile.parent().unwrap();
    let coarse: Vec<f32> = (0..CPU_HEIGHTS * CPU_HEIGHTS)
        .map(|k| 1000.0 + 100.0 * (k % CPU_HEIGHTS) as f32)
        .collect();
    let size = TILE as usize;
    let mut h = vec![-99_999.0; size * size];

    mark_no_data(&mut h, no_data(&Body::EARTH));
    fill_no_data(&mut h, tile, Some((parent, &coarse)));

    let (min, max) = tile.bounds();
    let east = DVec2::new(max.x - (max.x - min.x) / 512.0, f64::midpoint(min.y, max.y));

    assert!((f64::from(h[size * 128 + size - 1]) - bilinear(&coarse, parent, east)).abs() < 1.0);
    assert!(h[size * 128 + size - 1] > h[size * 128] && h[size * 128] >= 1000.0);
}

#[test]
fn deep_ground_of_other_bodies_is_data() {
    // Hellas and the South Pole-Aitken basin lie 8 and 9 km deep: data there; the 16-bit no-data is not
    let mut mars = vec![-8201.0, 21_241.0, -32_768.0, -1500.0];

    mark_no_data(&mut mars, no_data(&Body::MARS));
    assert!(!mars[0].is_nan() && mars[2].is_nan() && !mars[3].is_nan());

    let mut moon = vec![-9126.0, 10_767.0, -3.4e38];

    mark_no_data(&mut moon, no_data(&Body::MOON));
    assert!(!moon[0].is_nan() && moon[2].is_nan());
}

#[test]
fn relief_starts_coarser_on_smaller_bodies() {
    assert_eq!(terrain_levels(&Body::EARTH, None), (6, 15));
    assert_eq!(terrain_levels(&Body::EARTH, Some(3)), (6, 6));
    assert_eq!(terrain_levels(&Body::EARTH, Some(20)), (6, 15));
    assert_eq!(terrain_levels(&Body::MOON, Some(8)), (3, 8));
    assert_eq!(terrain_levels(&Body::MARS, Some(8)), (3, 8));

    // A body flatter than the Earth starts at level 6 all the same
    let flat = Body {
        relief: (-10.0, 10.0),
        ..Body::MOON
    };

    assert_eq!(terrain_levels(&flat, None), (6, 15));
}

#[test]
fn the_mask_marks_no_data() {
    // Ten pixels: the 2nd and the 10th invalid (bits 0), the mask's last byte only partly used
    let mut h: Vec<f32> = (0..10).map(|k| k as f32 * 100.0).collect();

    apply_mask(&mut h, &[0b1011_1111, 0b1000_0000]);
    assert!(h[1].is_nan() && h[9].is_nan());
    assert_eq!(h.iter().filter(|v| v.is_nan()).count(), 2);
    mark_no_data(&mut h, no_data(&Body::MARS));
    assert!(h[1].is_nan() && h[9].is_nan() && (h[8] - 800.0).abs() < 1e-6);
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

#[test]
fn ellipsoid_heights_add_the_geoid() {
    // A tile over Paris: the geoid is some 40-50 m above the ellipsoid there
    let n = 1u32 << 10;
    let m = crate::view::camera::mercator(2.35, 48.85);
    let tile = TileId::new(10, (m.x * f64::from(n)) as u32, (m.y * f64::from(n)) as u32);
    let mut h = vec![0f32; (TILE * TILE) as usize];

    to_ellipsoid(tile, &mut h);
    assert!(h.iter().all(|&v| v > 30.0 && v < 60.0), "{}", h[0]);
}
