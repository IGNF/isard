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
    let anchor = crate::body::geodesy::to_ecef(2.3522, 48.8566, 35.0);
    let rows = drape_rows(cells, anchor);
    let [east, north, up] = crate::body::geodesy::enu(2.3522, 48.8566);
    // Metres of a cell there
    let metres = 40_075_016.686 * 48.8566_f64.to_radians().cos() / n;
    let off = |offset: DVec3| {
        let p = offset.as_vec3();
        let linear = DVec2::new(
            f64::from(rows[0] * p.x + rows[1] * p.y + rows[2] * p.z + rows[3]),
            f64::from(rows[4] * p.x + rows[5] * p.y + rows[6] * p.z + rows[7]),
        );
        let g = crate::body::geodesy::from_ecef(anchor + offset);

        (linear - cells(camera::mercator(g.x, g.y))).length() * metres
    };

    assert!(off(north * 500.0 + up * 30.0) < 0.03);
    assert!(off(east * 500.0) < 0.03);
    assert!(off(north * 1000.0) < 0.1);
    assert!(off(DVec3::ZERO) < 1e-3);
}

use crate::raster::cache::Sample;

/// A cache that has level 7's tile (3, 4) in slot 9, its parent in slot 2, nothing else
fn cache(tile: TileId) -> Sample {
    let loaded = TileId::new(7, 3, 4);
    let parent = TileId::new(6, 1, 2);
    let ancestor = std::iter::successors(Some(tile), |t| t.parent()).find(|t| *t == loaded || *t == parent);

    match ancestor {
        Some(a) if a == loaded => Sample {
            front: Some((9, crate::raster::cache::crop(tile, a))),
            back: None,
            fade: 1.0,
        },
        Some(a) => Sample {
            front: Some((2, crate::raster::cache::crop(tile, a))),
            back: None,
            fade: 1.0,
        },
        None => Sample::NONE,
    }
}

#[test]
fn a_window_s_cells_are_what_the_cache_draws_its_tile_or_an_ancestor_standing_in() {
    // Level 8 over the footprint of level 7's tiles (3, 4) and (2, 4): 4 cells across, 2 down
    let (min, max) = (
        DVec2::new(2.0 / 128.0, 4.0 / 128.0),
        DVec2::new(3.99 / 128.0, 4.99 / 128.0),
    );
    let w = window(min, max, 8, cache).unwrap();

    assert_eq!((w.level, w.first, w.size), (8, (4, 8), (4, 2)));
    // (4, 8) at level 8 is the north-west quarter of (2, 4) at 7: its parent (1, 2) at 6 stands in
    assert_eq!(w.cells[0].front, Some((2, [0.0, 0.0, 0.25, 0.25])));
    // (6, 8) the north-west quarter of (3, 4), loaded
    assert_eq!(w.cells[2].front, Some((9, [0.0, 0.0, 0.5, 0.5])));
    assert_eq!(w.cells[7].front, Some((9, [0.5, 0.5, 1.0, 1.0])));
}

#[test]
fn a_wide_footprint_takes_a_coarser_level_and_none_is_off_the_grid() {
    let w = window(DVec2::new(0.1, 0.1), DVec2::new(0.3, 0.2), 12, |_| Sample::NONE).unwrap();

    assert!(w.size.0 <= WINDOW_SIDE && w.size.1 <= WINDOW_SIDE);
    assert_eq!(w.level, 5);
    assert!(window(DVec2::new(1.1, 0.1), DVec2::new(1.3, 0.2), 12, |_| Sample::NONE).is_none());
    assert!(window(DVec2::new(f64::NAN, 0.1), DVec2::new(0.3, 0.2), 12, |_| Sample::NONE).is_none());
}

#[test]
fn its_texels_give_each_cell_its_slot_and_place_in_its_tile() {
    let w = window(
        DVec2::new(4.0 / 256.0, 8.0 / 256.0),
        DVec2::new(4.5 / 256.0, 8.5 / 256.0),
        8,
        cache,
    )
    .unwrap();
    let texels = w.texels();

    assert_eq!(texels.len(), CELL_TEXELS);
    assert_eq!(texels[0], [2.0, 0.0, 0.0, 0.25]);
    assert_eq!(texels[1], [-1.0, 0.0, 0.0, 0.0]);
    assert_eq!(texels[2], [1.0, 0.0, 0.0, 0.0]);
}
