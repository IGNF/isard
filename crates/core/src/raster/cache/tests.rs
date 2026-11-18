use super::*;

fn selected(tile: TileId) -> Selected {
    Selected {
        tile,
        priority: 0.0,
        central: true,
    }
}

#[test]
fn crop_finds_the_tile_in_its_ancestor() {
    assert_eq!(crop(TileId::new(5, 3, 7), TileId::new(5, 3, 7)), [0.0, 0.0, 1.0, 1.0]);
    // The south-east quarter of its parent
    assert_eq!(crop(TileId::new(5, 3, 7), TileId::new(4, 1, 3)), [0.5, 0.5, 1.0, 1.0]);
    assert_eq!(crop(TileId::new(6, 4, 0), TileId::new(4, 1, 0)), [0.0, 0.0, 0.25, 0.25]);
}

#[test]
fn samples_write_eleven_floats() {
    let mut data = Vec::new();

    Sample::NONE.write(&mut data);
    assert_eq!(data, [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, -1.0, -1.0, 1.0]);
    data.clear();

    let s = Sample {
        front: Some((3, [0.0, 0.0, 1.0, 1.0])),
        back: Some((9, [0.5, 0.5, 1.0, 1.0])),
        fade: 0.25,
    };

    s.write(&mut data);
    assert_eq!(data, [0.0, 0.0, 1.0, 1.0, 0.5, 0.5, 1.0, 1.0, 3.0, 9.0, 0.25]);
}

#[test]
fn the_least_recently_used_slot_is_recycled_never_one_on_screen() {
    let mut cache = Cache::new(0, 20, 2);
    let (a, b, c) = (TileId::new(3, 0, 0), TileId::new(3, 1, 0), TileId::new(3, 2, 0));

    assert_eq!(cache.install(a, None, 1, 0.0), Install::Slot(0, None));
    assert_eq!(cache.install(b, None, 2, 0.0), Install::Slot(1, None));
    assert_eq!(cache.install(b, None, 2, 0.0), Install::Duplicate);
    // `a` drawn again later than `b`: `b` goes
    cache.sample(a, 3, 0.0, 0.0);
    assert_eq!(cache.install(c, None, 4, 0.0), Install::Slot(1, Some(b)));
    assert!(cache.contains(a) && cache.contains(c) && !cache.contains(b));
    // Both drawn in the current frame: no slot
    cache.sample(a, 5, 0.0, 0.0);
    cache.sample(c, 5, 0.0, 0.0);
    assert_eq!(cache.install(b, None, 5, 0.0), Install::Full);
    assert_eq!(cache.len(), 2);
}

#[test]
fn stale_tiles_are_drawn_asked_again_and_replaced_in_their_slot() {
    let mut cache = Cache::new(0, 20, 4);
    let (a, b) = (TileId::new(4, 1, 1), TileId::new(4, 2, 1));
    let mut plan = Plan::default();

    cache.install(a, None, 1, 0.0);
    cache.install(b, None, 1, 0.0);
    cache.make_stale();
    assert!(cache.contains(a) && !cache.is_fresh(a));
    // Drawn as they were, and asked for again
    cache.plan(&mut plan, &[selected(a), selected(b)], &[], 2, 0.0, Motion::default());
    assert_eq!(plan.tiles, [a, b]);
    assert_eq!(plan.missing, [a, b]);
    // The new image of `a` in its own slot; `b` not served any more: dropped
    assert_eq!(cache.install(a, None, 3, 10.0), Install::Slot(0, None));
    assert!(cache.is_fresh(a));
    assert!(cache.missing(b));
    assert!(!cache.contains(b));
    cache.plan(&mut plan, &[selected(a)], &[], 4, 20.0, Motion::default());
    assert_eq!(plan.missing, []);
}

#[test]
fn failures_cool_down_and_missing_tiles_stay_missing() {
    let mut cache = Cache::new(0, 20, 4);
    let (a, b) = (TileId::new(4, 1, 1), TileId::new(4, 2, 1));

    cache.failed(a, 1000.0);
    assert!(cache.is_failed(a, 2000.0) && !cache.is_failed(a, 3001.0));
    // Twice the delay after a second failure
    cache.failed(a, 1000.0);
    assert!(cache.is_failed(a, 4999.0) && !cache.is_failed(a, 5001.0));
    cache.missing(b);
    assert!(cache.is_failed(b, 1e12));
    assert_eq!(cache.failure_counts(2000.0), (1, 1));
    cache.succeeded(a);
    assert!(!cache.failed_before(a) && cache.failed_before(b));
}

#[test]
fn plan_covers_holes_with_a_coarse_tile_then_stands_in_with_ancestors() {
    let mut cache = Cache::new(0, 20, 16);
    let mut plan = Plan::default();
    let tile = TileId::new(10, 500, 300);

    cache.plan(&mut plan, &[selected(tile)], &[], 1, 0.0, Motion::default());
    // Nothing loaded: drawn anyway, its grand-parent asked first, then itself
    assert_eq!(plan.tiles, [tile]);

    let coarse = tile.parent().unwrap().parent().unwrap();

    assert_eq!(plan.missing, [coarse, tile]);
    assert_eq!(plan.urgent, [true, true]);
    // The grand-parent arrived: it stands in, only the tile is asked
    cache.install(coarse, None, 1, 0.0);
    cache.plan(&mut plan, &[selected(tile)], &[], 2, 0.0, Motion::default());
    assert_eq!(plan.tiles, [tile]);
    assert_eq!(plan.missing, [tile]);

    let (sample, fading) = cache.sample(tile, 2, 0.0, 0.0);

    assert!(!fading);
    assert_eq!(sample.front, Some((0, crop(tile, coarse))));

    // Off the screen center while the camera moves: it waits
    let off = Selected {
        central: false,
        ..selected(tile)
    };
    let motion = Motion {
        defer_off_center: true,
        ..Motion::default()
    };

    cache.plan(&mut plan, &[off], &[], 3, 0.0, motion);
    assert!(plan.missing.is_empty() && plan.deferred);

    // Off the center at rest: loaded, not urgent; the flight destination neither
    let far = TileId::new(10, 900, 900);

    cache.plan(&mut plan, &[off], &[far], 4, 0.0, Motion::default());
    assert_eq!(plan.missing, [tile, far]);
    assert_eq!(plan.urgent, [false, false]);
}

#[test]
fn a_view_wanting_more_tiles_than_the_pool_holds_keeps_its_nearest_ones() {
    let mut cache = Cache::new(0, 20, 4);
    let mut plan = Plan::default();
    let root = TileId::new(0, 0, 0);
    let [p, q, r, s, t] = [0, 1, 2, 3, 4].map(|x| TileId::new(3, x, 0));

    for tile in [root, p, q, r] {
        cache.install(tile, None, 1, 0.0);
    }

    // Five tiles wanted, by priority: three loaded, two standing in with the root; the pool is full of them, so
    // nothing more is asked for, and an arrival finds no slot
    let wanted: Vec<Selected> = [p, q, r, s, t].into_iter().map(selected).collect();

    cache.plan(&mut plan, &wanted, &[], 2, 0.0, Motion::default());
    assert_eq!(plan.tiles, [p, q, r, s, t]);
    assert_eq!(plan.missing, []);
    assert_eq!(cache.install(s, None, 2, 0.0), Install::Full);

    // Fewer wanted: two slots are held (p and the root), the others are free for the two tiles asked for
    let wanted: Vec<Selected> = [p, s, t].into_iter().map(selected).collect();

    cache.plan(&mut plan, &wanted, &[], 3, 0.0, Motion::default());
    assert_eq!(plan.missing, [s, t]);
    assert_eq!(cache.install(s, None, 3, 0.0), Install::Slot(2, Some(q)));
    assert!(cache.contains(p) && cache.contains(root) && !cache.contains(q));

    // Now three are held: room for one, the nearest of the rest
    let wanted: Vec<Selected> = [p, s, t, TileId::new(3, 5, 0)].into_iter().map(selected).collect();

    cache.plan(&mut plan, &wanted, &[], 4, 0.0, Motion::default());
    assert_eq!(plan.missing, [t]);
}

#[test]
fn a_failed_tile_asks_its_nearest_ancestor_instead() {
    let mut cache = Cache::new(0, 20, 16);
    let mut plan = Plan::default();
    let tile = TileId::new(8, 100, 100);

    cache.install(TileId::new(4, 6, 6), None, 1, 0.0);
    cache.missing(tile);
    cache.plan(&mut plan, &[selected(tile)], &[], 2, 0.0, Motion::default());
    assert_eq!(plan.missing, [tile.parent().unwrap()]);
    assert_eq!(plan.urgent, [false]);
}

#[test]
fn descendants_stand_in_when_zooming_out() {
    let mut cache = Cache::new(0, 20, 16);
    let mut plan = Plan::default();
    let tile = TileId::new(6, 10, 10);
    let children = tile.children();

    cache.install(children[0], None, 1, 0.0);
    cache.install(children[3].children()[1], None, 1, 0.0);
    cache.plan(&mut plan, &[selected(tile)], &[], 2, 0.0, Motion::default());
    assert_eq!(plan.tiles, [children[0], children[3].children()[1]]);
}

#[test]
fn fading_tiles_mix_with_their_stand_in() {
    let mut cache = Cache::new(0, 20, 16);
    let (parent, tile) = (TileId::new(3, 1, 1), TileId::new(4, 2, 2));

    cache.install(parent, None, 1, 0.0);
    cache.install(tile, None, 1, 1000.0);

    let (s, fading) = cache.sample(tile, 2, 1100.0, 200.0);

    assert!(fading);
    assert!((s.fade - 0.5).abs() < 1e-6);
    assert_eq!(s.back.map(|b| b.1), Some([0.0, 0.0, 0.5, 0.5]));

    // Done fading: alone
    let (s, fading) = cache.sample(tile, 3, 1300.0, 200.0);

    assert!(!fading && s.back.is_none());
}

#[test]
fn altitudes_come_from_the_finest_tile_bilinear() {
    let mut cache = Cache::new(0, 20, 16);
    let (coarse, fine) = (TileId::new(2, 1, 1), TileId::new(3, 2, 2));
    let flat = vec![10.0; CPU_HEIGHTS * CPU_HEIGHTS].into_boxed_slice();
    // A slope along x in the fine tile
    let slope: Box<[f32]> = (0..CPU_HEIGHTS * CPU_HEIGHTS)
        .map(|k| (k % CPU_HEIGHTS) as f32)
        .collect();

    cache.install(coarse, Some(flat.into()), 1, 0.0);
    assert_eq!(cache.altitude(glam::DVec2::new(0.3, 0.3)), Some(10.0));
    cache.install(fine, Some(slope.into()), 1, 0.0);

    // The middle of the fine tile, between samples 15 and 16
    let h = cache.altitude(glam::DVec2::new(0.3125, 0.3125)).unwrap();

    assert!((h - 15.5).abs() < 1e-9, "{h}");
    // Elsewhere in the coarse tile
    assert_eq!(cache.altitude(glam::DVec2::new(0.4, 0.4)), Some(10.0));
    assert_eq!(cache.altitude(glam::DVec2::new(0.9, 0.9)), None);
    assert_eq!(cache.heights(TileId::new(4, 5, 5), 2), [0.5, 0.5, 0.5, 1.0]);
}

#[test]
fn height_ranges_hold_every_level_loaded_over_the_extent() {
    let mut cache = Cache::new(0, 20, 16);
    let (coarse, fine) = (TileId::new(2, 1, 1), TileId::new(3, 2, 2));
    let flat: Box<[f32]> = vec![300.0; CPU_HEIGHTS * CPU_HEIGHTS].into_boxed_slice();
    // The fine tile rises along x, 0 to 31 m
    let slope: Box<[f32]> = (0..CPU_HEIGHTS * CPU_HEIGHTS)
        .map(|k| (k % CPU_HEIGHTS) as f32)
        .collect();
    // A small extent in the west of the fine tile
    let (min, max) = (glam::DVec2::new(0.251, 0.26), glam::DVec2::new(0.255, 0.264));

    // Nothing loaded: flat
    assert_eq!(cache.height_range(min, max), (0.0, 0.0));
    cache.install(fine, Some(slope.into()), 1, 0.0);
    // The fine tile's blocks there and next to them; 0 kept, no coarser tile holding it loaded
    let (lo, hi) = cache.height_range(min, max);

    assert_eq!(lo, 0.0);
    assert!(hi > 0.0 && hi < 16.0, "{hi}");
    cache.install(coarse, Some(flat.into()), 1, 0.0);
    // The coarse level too: up to 300 m
    assert_eq!(cache.height_range(min, max), (0.0, 300.0));
    // Elsewhere, over the coarse tile alone
    assert_eq!(
        cache.height_range(glam::DVec2::new(0.4, 0.4), glam::DVec2::new(0.401, 0.401)),
        (300.0, 300.0)
    );
}

#[test]
fn altitudes_wrap_across_the_antimeridian() {
    let mut cache = Cache::new(0, 20, 16);
    // Two tiles at the ends of the world, west at 100 m, east at 900 m
    let (west, east) = (TileId::new(3, 0, 3), TileId::new(3, 7, 3));

    cache.install(
        west,
        Some(vec![100.0; CPU_HEIGHTS * CPU_HEIGHTS].into_boxed_slice().into()),
        1,
        0.0,
    );
    cache.install(
        east,
        Some(vec![900.0; CPU_HEIGHTS * CPU_HEIGHTS].into_boxed_slice().into()),
        1,
        0.0,
    );

    let y = 3.5 / 8.0;

    // Just east of the antimeridian, on the next copy of the world: the western tile, not the eastern one
    assert_eq!(cache.altitude(glam::DVec2::new(1.01, y)), Some(100.0));
    // Just west of it, on the copy before
    assert_eq!(cache.altitude(glam::DVec2::new(-0.01, y)), Some(900.0));
    assert_eq!(cache.altitude(glam::DVec2::new(0.99, y)), Some(900.0));
    assert_eq!(cache.altitude(glam::DVec2::new(f64::NAN, y)), None);
    assert_eq!(cache.altitude(glam::DVec2::new(f64::INFINITY, y)), None);
}

#[test]
fn missing_tiles_are_remembered_within_a_bound() {
    let mut cache = Cache::new(0, 20, 4);
    let first = TileId::new(20, 0, 0);

    for k in 0..=MAX_MISSING as u32 {
        cache.missing(TileId::new(20, k, 0));
    }
    // The oldest forgotten, the newest kept, the count without walking them
    assert!(!cache.is_failed(first, 0.0));
    assert!(cache.is_failed(TileId::new(20, MAX_MISSING as u32, 0), 0.0));
    assert_eq!(cache.failure_counts(0.0), (0, MAX_MISSING));

    // A tile marked missing again keeps its place; one that arrived is forgotten
    let again = TileId::new(20, 5, 0);

    cache.missing(again);
    cache.succeeded(TileId::new(20, 6, 0));
    for k in 0..MAX_MISSING as u32 - 2 {
        cache.missing(TileId::new(19, k, 0));
    }
    assert!(cache.is_failed(again, 0.0));
    assert!(cache.missing.len() <= MAX_MISSING && cache.missing_order.len() <= 2 * MAX_MISSING);
    // Tiles in cooldown: those whose cooldown is over let go past the bound
    for k in 0..MAX_COOLING as u32 + 10 {
        cache.failed(TileId::new(18, k, 0), f64::from(k) * 100_000.0);
    }
    assert!(cache.failed.len() < MAX_COOLING);
}
