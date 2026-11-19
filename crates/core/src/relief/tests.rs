use super::*;
use crate::raster::CPU_HEIGHTS;

#[test]
fn the_geoid_only_when_asked_and_on_the_earth() {
    assert!(!terrain_geoid(None, &Body::EARTH));
    assert!(terrain_geoid(Some(true), &Body::EARTH));
    assert!(!terrain_geoid(Some(false), &Body::EARTH));
    assert!(!terrain_geoid(Some(true), &Body::MOON));
    assert!(!terrain_geoid(Some(true), &Body::MARS));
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
fn ellipsoid_heights_add_the_geoid() {
    // A tile over Paris: the geoid is some 40-50 m above the ellipsoid there
    let n = 1u32 << 10;
    let m = crate::view::camera::mercator(2.35, 48.85);
    let tile = TileId::new(10, (m.x * f64::from(n)) as u32, (m.y * f64::from(n)) as u32);
    let mut h = vec![0f32; (TILE * TILE) as usize];

    to_ellipsoid(tile, &mut h);
    assert!(h.iter().all(|&v| v > 30.0 && v < 60.0), "{}", h[0]);
}
