use super::*;
use crate::view::camera::{Camera, Conic};
use crate::view::tiles::select_lifted;

/// The Géoplateforme's Lambert-93 sets (`2154_10cm_6_20`, `2154_5cm_6_22`…): one pyramid from (0, 12 000 000), its
/// level 0's tile 209 715.2 m a pixel, 256 pixels
fn lambert93() -> Grid {
    Grid::new(
        Plane::Conic(Conic::from_epsg(2154).unwrap()),
        DVec2::new(0.0, 12_000_000.0),
        209_715.2 * 256.0,
    )
}

#[test]
fn the_pantheon_falls_in_its_lambert_93_tile() {
    let grid = lambert93();
    // The Panthéon, Paris: X 652 017.553 m, Y 6 860 884.965 m in Lambert-93 (PROJ's cs2cs)
    let u = grid.from_mercator(mercator(2.346_177, 48.846_222));
    let metres = grid.metres(u);

    assert!(
        metres.distance(DVec2::new(652_017.553, 6_860_884.965)) < 0.01,
        "{metres}"
    );

    // Level 19: 0.4 m a pixel, 102.4 m a tile
    let tile = grid.tile_at(u, 19).unwrap();

    assert_eq!(
        (tile.x, tile.y),
        ((652_017.553 / 102.4) as u32, ((12e6 - 6_860_884.965) / 102.4) as u32)
    );
    assert_eq!(grid.tile_at(DVec2::new(-0.1, 0.5), 3), None);
}

#[test]
fn a_place_of_the_grid_is_where_the_view_puts_it_on_its_plane() {
    let grid = lambert93();

    for (center, zoom) in [((2.35, 48.85), 15.0), ((5.72, 45.19), 11.0), ((-1.55, 47.22), 8.0)] {
        let frame = PlaneFrame::new(grid.plane, mercator(center.0, center.1), 512.0 * 2f64.powf(zoom));
        let (scale, offset) = grid.on_plane(&frame).unwrap();

        for (lon, lat) in [(center.0, center.1), (center.0 + 0.3, center.1 - 0.2), (2.0, 46.5)] {
            let m = mercator(lon, lat);
            let p = grid.from_mercator(m) * scale + offset;

            assert!(
                p.distance(frame.offset(m)) < 1e-3,
                "{lon} {lat}: {p} {}",
                frame.offset(m)
            );
        }
    }
}

#[test]
fn a_tile_is_a_square_on_the_plane_and_comes_back_from_mercator() {
    let grid = lambert93();
    let frame = PlaneFrame::new(grid.plane, mercator(2.35, 48.85), 512.0 * 2f64.powi(14));
    let (scale, _) = grid.on_plane(&frame).unwrap();
    let tile = grid.tile_at(grid.from_mercator(mercator(2.35, 48.85)), 18).unwrap();
    let (min, max) = tile.bounds();

    // 204.8 m a tile at level 18, the same pixels both ways
    assert!(((max.x - min.x) * scale - 204.8 * frame.pixels_per_metre()).abs() < 1e-9);
    assert!(((max.y - min.y) * scale - 204.8 * frame.pixels_per_metre()).abs() < 1e-9);

    let corner = grid.to_mercator(min);

    assert!(grid.from_mercator(corner).distance(min) < 1e-12);
}

#[test]
fn another_plane_is_not_the_grid_s() {
    let grid = lambert93();
    let cc49 = PlaneFrame::new(
        Plane::Conic(Conic::from_epsg(3949).unwrap()),
        mercator(2.35, 48.85),
        1e6,
    );

    assert!(grid.on_plane(&cc49).is_none());
    assert!(!grid.is_native_in(Some(&cc49)));
    assert!(!grid.is_native_in(None));
}

/// A camera over Paris in a Lambert-93 view, 1280 × 720
fn paris(zoom: f64, pitch: f64) -> Camera {
    let mut c = Camera::new(2.35, 48.85, zoom);

    c.width = 1280.0;
    c.height = 720.0;
    c.pitch = pitch;
    c.plane = Plane::from_epsg(2154);

    c
}

#[test]
fn the_ground_in_view_falls_in_the_tiles_selected_flat_and_tilted() {
    let grid = lambert93();

    for pitch in [0.0, 60.0] {
        let c = paris(15.0, pitch);
        let view = c.view();
        let tiles = grid.select(
            &view,
            (6, 20),
            362.0,
            f64::INFINITY,
            (&ReliefTops::default(), &Previous::default()),
        );

        assert!(!tiles.is_empty(), "pitch {pitch}");

        let holds = |u: DVec2| {
            tiles.iter().any(|s| {
                let (min, max) = s.tile.bounds();

                (min.x..max.x).contains(&u.x) && (min.y..max.y).contains(&u.y)
            })
        };

        for j in 0..=12 {
            for i in 0..=20 {
                let (x, y) = (f64::from(i) * 64.0, f64::from(j) * 60.0);

                if let Some(m) = c.ground_at(&view, x.min(1279.5), y.min(719.5), 0.0) {
                    assert!(holds(grid.from_mercator(m)), "pitch {pitch}: ({x}, {y}) uncovered");
                }
            }
        }
    }
}

#[test]
fn its_tiles_measure_what_mercator_s_do_and_as_many() {
    let grid = lambert93();

    for pitch in [0.0, 60.0] {
        let c = paris(15.0, pitch);
        let view = c.view();
        let none = (&ReliefTops::default(), &Previous::default());
        let ours = grid.select(&view, (6, 20), 362.0, f64::INFINITY, none);
        let mercator = select_lifted(&view, (0, 19), 362.0, f64::INFINITY, none);
        let ratio = ours.len() as f64 / mercator.len() as f64;

        assert!(
            (0.6..1.6).contains(&ratio),
            "pitch {pitch}: {} against {}",
            ours.len(),
            mercator.len()
        );

        // The tile under the center measures about tile_px: between half and once it
        let center = grid.from_mercator(view.center);
        let under = ours
            .iter()
            .find(|s| {
                let (min, max) = s.tile.bounds();

                (min.x..max.x).contains(&center.x) && (min.y..max.y).contains(&center.y)
            })
            .unwrap();
        let (scale, _) = grid.on_plane(view.plane.as_ref().unwrap()).unwrap();
        let side = scale / 2f64.powi(i32::from(under.tile.z));

        assert!(
            (362.0 / 2.0..=362.0).contains(&side),
            "pitch {pitch}: {side} px at level {}",
            under.tile.z
        );
        assert!(under.central);
    }
}

#[test]
fn a_tile_split_before_stays_split_a_little_longer() {
    let grid = lambert93();
    let none = ReliefTops::default();
    // A zoom where the tile under the center just splits: its children measure a little over half tile_px
    let c = paris(14.6, 0.0);
    let view = c.view();
    let first = grid.select(&view, (6, 20), 362.0, f64::INFINITY, (&none, &Previous::default()));
    let mut previous = Previous::default();

    previous.hold(first.iter().map(|s| s.tile));

    // Out a little: fresh, coarser; held, as before
    let out = paris(14.5, 0.0).view();
    let fresh = grid.select(&out, (6, 20), 362.0, f64::INFINITY, (&none, &Previous::default()));
    let held = grid.select(&out, (6, 20), 362.0, f64::INFINITY, (&none, &previous));
    let deepest = |s: &[Selected]| s.iter().map(|t| t.tile.z).max().unwrap_or(0);

    // Fresh, the view goes back to the coarser level; held, the finer one stays
    assert!(
        deepest(&held) > deepest(&fresh),
        "held {} fresh {}",
        deepest(&held),
        deepest(&fresh)
    );
    assert!(held.len() > fresh.len());
}

#[test]
fn another_view_selects_nothing() {
    let grid = lambert93();
    let mercator_view = Camera::new(2.35, 48.85, 15.0).view();

    assert!(
        grid.select(
            &mercator_view,
            (6, 20),
            362.0,
            f64::INFINITY,
            (&ReliefTops::default(), &Previous::default())
        )
        .is_empty()
    );
}

#[test]
fn a_tile_s_top_is_the_highest_of_the_mercator_tiles_under_it() {
    let grid = lambert93();
    let paris = grid.from_mercator(mercator(2.35, 48.85));
    // A level 16 tile of the grid, 819.2 m: about a level 15 Mercator tile at Paris' latitude (803 m there)
    let tile = grid.tile_at(paris, 16).unwrap();
    let (min, max) = tile.bounds();
    let at = |u: DVec2, z: u8| {
        let m = grid.to_mercator(u);
        let n = f64::from(1u32 << z);

        TileId::new(z, (m.x * n) as u32, (m.y * n) as u32)
    };
    let middle = (min + max) / 2.0;
    let corners = [min, DVec2::new(max.x, min.y), DVec2::new(min.x, max.y), max, middle];
    let tops = ReliefTops::new(
        corners
            .iter()
            .zip([80.0, 95.0, 110.0, 130.0, 60.0])
            .map(|(u, h)| (at(*u, 15), h))
            .collect(),
    );

    // The highest of the Mercator tiles under its corners and its middle
    assert_eq!(grid.top(tile, &tops), Some(130.0));

    // Where those are missing, their ancestor's top stands in, higher than any of its tiles: on the safe side
    let coarse = ReliefTops::new([(at(paris, 3), 4000.0)].into_iter().collect());

    assert_eq!(grid.top(tile, &coarse), Some(4000.0));
    assert_eq!(grid.top(tile, &ReliefTops::default()), None);
}

#[test]
fn a_mercator_tile_s_footprint_holds_all_its_points() {
    let grid = lambert93();

    for tile in [
        TileId::new(15, 16597, 11273),
        TileId::new(10, 518, 352),
        TileId::new(6, 32, 22),
    ] {
        let (min, max) = grid.footprint(tile).unwrap();
        let (a, b) = tile.bounds();

        for j in 0..=16 {
            for i in 0..=16 {
                let m = a + (b - a) * DVec2::new(f64::from(i), f64::from(j)) / 16.0;
                let u = grid.from_mercator(m);

                assert!(
                    u.cmpge(min).all() && u.cmple(max).all(),
                    "{tile:?}: {u} out of {min} {max}"
                );
            }
        }
    }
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
    let w = crate::view::page::window(min, max, level, |_| crate::raster::cache::Sample::NONE).unwrap();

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
            let w = crate::view::page::window(min, max, level, |_| crate::raster::cache::Sample::NONE).unwrap();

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
