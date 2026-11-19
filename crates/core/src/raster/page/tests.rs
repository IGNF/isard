use super::*;

#[test]
fn deepest_tile_wins() {
    // Extent inside tile 10/512/340, table at level 12
    let (min, max) = (DVec2::new(0.5001, 0.3321), DVec2::new(0.5009, 0.3323));
    let tiles = [
        (TileId::new(6, 32, 21), 7u16),
        (TileId::new(12, (0.5001 * 4096.0) as u32, (0.3321 * 4096.0) as u32), 3),
    ];
    let t = table(min, max, 12, tiles.into_iter());

    assert_eq!(t.level, 12);
    assert_eq!(t.size, (4, 2));
    assert_eq!(t.cells[0], [3, 12, 1, 0]);
    assert_eq!(t.cells[1], [7, 6, 1, 0]);
}

#[test]
fn wide_extents_take_coarser_levels() {
    let t = table(DVec2::new(0.4, 0.3), DVec2::new(0.6, 0.35), 15, std::iter::empty());

    assert!(t.size.0 <= MAX_SIDE && t.size.1 <= MAX_SIDE, "{:?}", t.size);
    assert!(t.level < 15);
    assert!(t.cells.iter().all(|c| c[2] == 0));
}

#[test]
fn finer_tiles_than_the_table_are_left_out() {
    let t = table(
        DVec2::new(0.0, 0.0),
        DVec2::new(0.9, 0.9),
        15,
        [(TileId::new(15, 0, 0), 1u16)].into_iter(),
    );

    assert!(t.level < 15);
    assert!(t.cells.iter().all(|c| c[2] == 0));
}

#[test]
fn odd_inputs_do_not_panic() {
    // Corners swapped, NaN, a slot past 255, a level past 31
    let t = table(
        DVec2::new(0.6, 0.4),
        DVec2::new(0.5, 0.3),
        40,
        [(TileId::new(0, 0, 0), 300u16)].into_iter(),
    );

    assert!(t.cells.iter().all(|c| c[2] == 0));

    let t = table(DVec2::NAN, DVec2::NAN, 12, std::iter::empty());

    assert_eq!(t.size, (1, 1));
}

#[test]
fn the_drape_rows_follow_mercator_within_centimetres_over_a_tile() {
    use crate::view::camera;
    use glam::DVec3;

    // A table at level 20 over Paris; points 500 m from the anchor (30 m up: a roof) and 1 km
    let n = f64::from(1u32 << 20);
    let anchor_m = camera::mercator(2.3522, 48.8566);
    let first = (anchor_m * n).floor() - DVec2::splat(8.0);
    let cells = |m: DVec2| m * n - first;
    let anchor = isard_geodesy::body::to_ecef(2.3522, 48.8566, 35.0);
    let rows = drape_rows(cells, anchor);
    let [east, north, up] = isard_geodesy::body::enu(2.3522, 48.8566);
    // Metres of a cell there
    let metres = 40_075_016.686 * 48.8566_f64.to_radians().cos() / n;
    let off = |offset: DVec3| {
        let p = offset.as_vec3();
        let linear = DVec2::new(
            f64::from(rows[0] * p.x + rows[1] * p.y + rows[2] * p.z + rows[3]),
            f64::from(rows[4] * p.x + rows[5] * p.y + rows[6] * p.z + rows[7]),
        );
        let g = isard_geodesy::body::from_ecef(anchor + offset);

        (linear - cells(camera::mercator(g.x, g.y))).length() * metres
    };

    assert!(off(north * 500.0 + up * 30.0) < 0.03);
    assert!(off(east * 500.0) < 0.03);
    assert!(off(north * 1000.0) < 0.1);
    assert!(off(DVec3::ZERO) < 1e-3);
}
