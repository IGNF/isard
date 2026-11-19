use super::*;
use crate::cartography::grid::Grid;
use crate::view::camera::{Camera, ReliefTops};
use crate::view::tiles::{Previous, select_lifted};
use isard_geodesy::projection::Projection;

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

/// The Géoplateforme's Lambert-93 sets (`2154_10cm_6_20`, `2154_5cm_6_22`…): one pyramid from (0, 12 000 000), its
/// level 0's tile 209 715.2 m a pixel, 256 pixels
fn lambert93() -> Grid {
    Grid::new(
        Projection::from_epsg(2154).unwrap(),
        DVec2::new(0.0, 12_000_000.0),
        209_715.2 * 256.0,
    )
}

/// A camera over Paris in a Lambert-93 view, 1280 × 720
fn paris(zoom: f64, pitch: f64) -> Camera {
    let mut c = Camera::new(2.35, 48.85, zoom);

    c.width = 1280.0;
    c.height = 720.0;
    c.pitch = pitch;
    c.plane = Projection::from_epsg(2154);

    c
}

#[test]
fn a_ground_tile_s_window_level_is_the_finest_of_the_plan_over_it() {
    let grid = lambert93();
    let c = paris(15.0, 60.0);
    let view = c.view();
    let plan: Vec<TileId> = grid
        .select(
            &view,
            (6, 20),
            362.0,
            f64::INFINITY,
            (&ReliefTops::default(), &Previous::default()),
        )
        .into_iter()
        .map(|s| s.tile)
        .collect();
    // The ground tile under the center: the one Mercator's selection draws there
    let m = view.center;
    let ground = select_lifted(
        &view,
        (0, 19),
        362.0,
        f64::INFINITY,
        (&ReliefTops::default(), &Previous::default()),
    );
    let under = ground
        .iter()
        .map(|s| s.tile)
        .find(|t| {
            let (a, b) = t.bounds();

            (a.x..b.x).contains(&m.x) && (a.y..b.y).contains(&m.y)
        })
        .unwrap();
    let footprint = grid.footprint(under).unwrap();
    let level = grid.finest_over(footprint, &plan).unwrap();
    let (min, max) = footprint;
    let w = window(min, max, level, |_| Sample::NONE).unwrap();

    // Near the center, the plan's tiles are about the ground tile's size: its window a few cells, at that level
    assert!((16..=18).contains(&level), "{level}");
    assert_eq!(w.level, level);
    assert!(
        w.size.0 <= 4 && w.size.1 <= 4,
        "{under:?} at level {level}: {:?}",
        w.size
    );
    assert_eq!(grid.finest_over((DVec2::splat(0.9), DVec2::splat(0.95)), &plan), None);
}

#[test]
fn every_ground_tile_s_window_keeps_the_plan_s_level_flat_and_tilted() {
    let grid = lambert93();

    for (zoom, pitch) in [(15.0, 0.0), (15.0, 60.0), (12.0, 45.0), (17.5, 70.0)] {
        let view = paris(zoom, pitch).view();
        let none = (&ReliefTops::default(), &Previous::default());
        let plan: Vec<TileId> = grid
            .select(&view, (6, 20), 362.0, f64::INFINITY, none)
            .into_iter()
            .map(|s| s.tile)
            .collect();
        let ground = select_lifted(&view, (0, 19), 362.0, f64::INFINITY, none);
        let (mut kept, mut largest) = (0, 0);

        for s in &ground {
            let footprint = grid.footprint(s.tile).unwrap();
            let Some(level) = grid.finest_over(footprint, &plan) else {
                continue;
            };
            let (min, max) = footprint;
            let w = window(min, max, level, |_| Sample::NONE).unwrap();

            kept += usize::from(w.level == level);
            largest = largest.max(w.size.0.max(w.size.1));
        }

        // Coarsened windows draw blurred: none expected
        assert_eq!(
            kept,
            ground.len(),
            "zoom {zoom} pitch {pitch}: {kept} of {} kept, {largest} cells at most",
            ground.len()
        );
    }
}
