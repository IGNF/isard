//! Tile selection: a quadtree walk that keeps the tiles the view sees (`isard_map::camera::tiles::TileMeasure`: inside
//! the frustum, in front of the horizon on the globe) and refines each one until it covers about `tile_px` CSS pixels
//! on screen. Under a tilted camera, nearby tiles get fine and the horizon stays coarse (some 40 % fewer tiles at 70°),
//! and the pool of a layer holds the view. The rasters, the relief and the grids select their tiles here; the vector
//! tiles stream theirs (`isard_graphic_engine::streaming`) with the same measure.

use isard_map::camera::View;
use isard_map::camera::tiles::{GLOBE_MIN_Z, MAX_Z, ReliefTops, TileId, TileMeasure, contains};
use std::collections::HashSet;
use std::hash::BuildHasher;

/// Upper bound on the tiles of one selection
pub(crate) const MAX_TILES: usize = 400;
/// How far under its size a tile the previous selection split stays split (`Previous`): its children go back to it
/// under `tile_px` over this
const HYSTERESIS: f64 = 1.15;
/// The tiles a view's previous selection split (`select_lifted`), which the next one holds to: as the camera rests or
/// slowly moves near the size where a tile splits, its level does not go back and forth from frame to frame. A tile
/// splits where a fresh selection would split it, never later: nothing is coarser than without
#[derive(Clone, Debug, Default)]
pub struct Previous {
    /// The ancestors of the tiles selected
    split: HashSet<TileId>,
}

impl Previous {
    /// Holds the tiles of a selection, in place of those held
    pub fn hold(&mut self, tiles: impl IntoIterator<Item = TileId>) {
        self.split.clear();

        for tile in tiles {
            // Up to an ancestor already there: its own are there too
            for parent in std::iter::successors(tile.parent(), |p| p.parent()) {
                if !self.split.insert(parent) {
                    break;
                }
            }
        }
    }

    /// How much of its size a tile may measure and stay whole: less for one split before
    pub(crate) fn margin(&self, tile: TileId) -> f64 {
        if self.split.contains(&tile) {
            1.0 / HYSTERESIS
        } else {
            1.0
        }
    }
}

/// A tile to draw, with its loading priority
#[derive(Clone, Copy, Debug)]
pub struct Selected {
    /// The tile
    pub tile: TileId,
    /// Lower loads first: distance to the camera, raised away from the screen center
    pub priority: f64,
    /// Inside the foveated cone
    pub central: bool,
}

/// Tiles to draw, by priority (screen center and near the camera first). `tile_px`: target size of a tile on screen
/// (CSS pixels).
#[must_use]
pub fn select(view: &View, min_z: u8, max_z: u8, tile_px: f64) -> Vec<Selected> {
    select_within(view, min_z, max_z, tile_px, f64::INFINITY)
}

/// `select`, toward the horizon no farther than `reach` times the screen center's distance: what a weaker device
/// leaves out (a city's tiles there are its whole detail, a tilted view's far ones covering square kilometres, mostly
/// above the screen's top edge or in the fog)
#[must_use]
pub fn select_within(view: &View, min_z: u8, max_z: u8, tile_px: f64, reach: f64) -> Vec<Selected> {
    select_lifted(
        view,
        (min_z, max_z),
        tile_px,
        reach,
        (&ReliefTops::default(), &Previous::default()),
    )
}

/// `select_within` over relief, held to the previous selection: each tile lifted to the highest ground under it
/// (`tops`), the summits rising into view from under the screen's edge selected too; a tile the previous selection
/// split (`previous`) kept split until it measures `HYSTERESIS` times less than its size
#[must_use]
pub fn select_lifted(
    view: &View,
    (min_z, max_z): (u8, u8),
    tile_px: f64,
    reach: f64,
    (tops, previous): (&ReliefTops, &Previous),
) -> Vec<Selected> {
    // Tile coordinates are u32: levels past 30 do not exist
    let (min_z, max_z) = (min_z.min(MAX_Z), max_z.min(MAX_Z));
    let globe = view.globe.factor > 0.0;
    let mut out = Vec::new();
    let mut stack = vec![TileId::new(0, 0, 0)];
    let measure = TileMeasure::new(view, tops, reach);

    while let Some(tile) = stack.pop() {
        let Some(seen) = measure.measure(tile) else {
            continue;
        };
        let fine_enough = seen.size <= tile_px * previous.margin(tile);
        let refine = if tile.z < min_z {
            // Below the layer's first level: go down only if that level would be about the right size, as this tile
            // measures it, or at the view center, where a tile of that level has its size on the plane (large tiles of
            // the globe seen from a pitched camera have their samples far away, and measure too small)
            let first = 2f64.powi(i32::from(min_z - tile.z));

            seen.apparent / first > tile_px / 2.0
                || (contains(tile, view.center) && view.world_size / 2f64.powi(i32::from(min_z)) > tile_px / 2.0)
        } else {
            tile.z < max_z && (!fine_enough || (globe && tile.z < GLOBE_MIN_Z))
        };

        if refine && out.len() + stack.len() < MAX_TILES {
            stack.extend(tile.children());
        } else if tile.z >= min_z {
            out.push(Selected {
                tile,
                priority: seen.priority,
                central: seen.central,
            });
        }
    }
    out.sort_by(|p, q| p.priority.total_cmp(&q.priority));

    out
}

/// Every ancestor of `tiles`: a tile among them has some of them inside it
#[must_use]
pub fn ancestors<'a>(tiles: impl IntoIterator<Item = &'a TileId>) -> HashSet<TileId> {
    tiles
        .into_iter()
        .flat_map(|&t| std::iter::successors(t.parent(), |p| p.parent()))
        .collect()
}

/// Of `tiles`, what `drawn` (tiles that do not overlap) leaves uncovered: a tile with a drawn ancestor (or itself
/// drawn) left out, one with drawn tiles inside it split into its children, `depth` levels at most (kept whole past
/// them, over what is drawn there), one with none kept
#[must_use]
pub fn uncovered<S: BuildHasher>(tiles: &[TileId], drawn: &HashSet<TileId, S>, depth: u8) -> Vec<TileId> {
    let inside = ancestors(drawn);
    let covered = |tile: TileId| std::iter::successors(Some(tile), |t| t.parent()).any(|t| drawn.contains(&t));
    let mut out = Vec::new();
    let mut stack: Vec<(TileId, u8)> = tiles.iter().map(|&t| (t, 0)).collect();

    while let Some((tile, level)) = stack.pop() {
        if covered(tile) {
            continue;
        }
        if inside.contains(&tile) && level < depth {
            stack.extend(tile.children().map(|c| (c, level + 1)));
        } else {
            out.push(tile);
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use isard_map::camera::Camera;

    fn select(view: &View, min_z: u8, max_z: u8, tile_px: f64) -> Vec<TileId> {
        super::select(view, min_z, max_z, tile_px)
            .into_iter()
            .map(|s| s.tile)
            .collect()
    }

    fn camera(zoom: f64, pitch: f64) -> Camera {
        let mut c = Camera::new(2.424_573, 48.845_726, zoom);

        c.width = 1600.0;
        c.height = 900.0;
        c.pitch = pitch;

        c
    }

    #[test]
    fn a_coarse_first_level_shows_under_a_pitched_globe() {
        // The relief of Mars from level 3 (elevation tiles of 2896 px): over Olympus Mons at zoom 6, pitched, on the
        // globe; the tiles of level 0 to 2 measure too small there (their samples far from the camera)
        let mut c = Camera::new(-133.5, 14.0, 6.0);

        c.globe = true;
        c.width = 960.0;
        c.height = 600.0;
        c.pitch = 75.0;

        let tiles = select(&c.view(), 3, 8, 2896.0);

        assert!(tiles.iter().any(|&t| contains(t, c.center)), "{tiles:?}");
        // Zoomed out, still none: the Earth's relief from level 6 does not load on the globe
        c.zoom = 4.0;
        assert_eq!(select(&c.view(), 3, 8, 2896.0), Vec::new());

        let mut earth = camera(6.5, 60.0);

        earth.globe = true;
        assert_eq!(select(&earth.view(), 6, 15, 2896.0), Vec::new());
    }

    #[test]
    fn a_globe_seen_from_close_and_pitched_has_tiles() {
        // Olympus Mons from the south at zoom 6.3, pitch 66, a sphere to the horizon: no sample of the coarse tiles
        // faces the camera, the tiles under it must still be found
        let mut c = Camera::new(-133.6, 15.6, 6.3);

        c.globe = true;
        c.width = 1790.0;
        c.height = 678.0;
        c.max_pitch = 85.0;
        c.pitch = 66.0;

        let view = c.view();

        assert!((view.globe.factor - 1.0).abs() < 1e-12);

        let tiles = select(&view, 0, 7, 362.0);

        assert!(tiles.iter().any(|&t| contains(t, c.center)), "{tiles:?}");
        assert!(tiles.len() < MAX_TILES);
    }

    #[test]
    fn a_globe_seen_along_its_horizon_has_tiles() {
        // Down Valles Marineris from the west at zoom 6.6, pitch 70: every sample of the root tile lies beyond one
        // plane of the frustum
        let mut c = Camera::new(-80.0, -6.5, 6.6);

        c.globe = true;
        c.width = 1790.0;
        c.height = 678.0;
        c.max_pitch = 85.0;
        c.pitch = 70.0;
        c.bearing = 100.0;

        let tiles = select(&c.view(), 0, 7, 362.0);

        assert!(tiles.iter().any(|&t| contains(t, c.center)), "{tiles:?}");
        assert!(tiles.len() < MAX_TILES);
    }

    #[test]
    fn the_ground_under_the_bottom_edge_of_a_pitched_globe_has_its_tiles() {
        // Over the Jura looking east at zoom 5.75, pitch 69: every sample of the tile of level 2 west of Greenwich
        // lies under the bottom plane of the frustum, the sphere bulging between them into view; its whole quarter was
        // left out, the globe's color showing in a wedge along the bottom edge
        let mut c = Camera::new(6.3, 46.85, 5.75);

        c.globe = true;
        c.width = 1232.0;
        c.height = 680.0;
        c.pitch = 69.0;
        c.bearing = 90.0;

        let view = c.view();
        let tiles = select(&view, 0, 19, 362.0);
        let bottom = (0..=40).filter_map(|i| c.ground_at(&view, f64::from(i) * 30.0 + 0.5, 679.5, 0.0));

        bottom.for_each(|m| assert!(tiles.iter().any(|&t| contains(t, m)), "{m:?}"));
    }

    #[test]
    fn far_tiles_coarsen_with_their_distance() {
        // Pitched 70° over Paris, a 1575 × 855 map: 95 tiles (156 if every one covered `tile_px`), within the 96
        // slots of a pool of 512 px tiles with their stand-ins; the nearest as fine as before
        let mut c = camera(15.6, 70.0);

        c.width = 1575.0;
        c.height = 855.0;

        let tiles = select(&c.view(), 0, 19, 362.0);

        assert!(tiles.len() <= 96, "{}", tiles.len());
        assert_eq!(tiles.iter().map(|t| t.z).max(), Some(18));

        // Seen from above, nothing changes: every tile is about as far as the center
        let flat = camera(14.0, 0.0);

        assert!(select(&flat.view(), 0, 19, 362.0).iter().all(|t| t.z == 15));
    }

    #[test]
    fn a_first_person_eye_loads_what_it_looks_at_first() {
        // Standing in the street looking north, near the horizon: the tiles ahead are in the fovea, not those under
        // the feet
        let mut c = camera(17.0, 80.0);

        c.first_person = Some(isard_map::camera::FirstPerson { height: 1.7, fov: 1.2 });

        let selected = super::select(&c.view(), 0, 19, 362.0);
        let central: Vec<TileId> = selected.iter().filter(|s| s.central).map(|s| s.tile).collect();

        assert!(central.iter().all(|t| t.bounds().0.y < c.center.y), "{central:?}");
        assert!(
            central.iter().filter(|t| t.bounds().1.y < c.center.y).count() > 2,
            "{central:?}"
        );
    }

    #[test]
    fn summits_rising_from_under_the_screen_have_their_tiles() {
        // A valley at the center (500 m), pitched: the tiles just under the screen's bottom edge are out at 0 to
        // 1000 m, but a summit of 4000 m there rises into view
        let mut c = camera(12.0, 60.0);

        c.elevation = 500.0;

        let plain = select(&c.view(), 0, 14, 362.0);
        let below: Vec<TileId> = plain
            .iter()
            .flat_map(|t| t.parent().into_iter())
            .flat_map(TileId::children)
            .filter(|t| !plain.contains(t) && t.bounds().0.y > c.center.y)
            .collect();
        let tops: std::collections::HashMap<TileId, f32> = below
            .iter()
            .flat_map(|&t| std::iter::successors(Some(t), |t| t.parent()))
            .map(|t| (t, 4000.0))
            .collect();

        let tops = isard_map::camera::tiles::ReliefTops::new(tops);
        let lifted = super::select_lifted(&c.view(), (0, 14), 362.0, f64::INFINITY, (&tops, &Previous::default()));

        assert_ne!(below.len(), 0);
        assert!(
            lifted.len() > plain.len(),
            "{} tiles, {} before",
            lifted.len(),
            plain.len()
        );
    }

    #[test]
    fn flat_view_uses_one_level() {
        let c = camera(14.0, 0.0);
        let tiles = select(&c.view(), 0, 19, 362.0);

        assert!(tiles.iter().all(|t| t.z == 15), "{tiles:?}");
        // 1600 × 900 px at 256 px per tile: about 7 × 4 tiles, plus the borders
        assert!((20..=60).contains(&tiles.len()), "{}", tiles.len());
    }

    #[test]
    fn tilted_view_coarsens_towards_the_horizon() {
        let c = camera(15.0, 70.0);
        let tiles = select(&c.view(), 0, 19, 362.0);
        let (lo, hi) = (
            tiles.iter().map(|t| t.z).min().unwrap(),
            tiles.iter().map(|t| t.z).max().unwrap(),
        );

        assert!(hi - lo >= 3, "{lo}..{hi}");
        assert!(tiles.len() < MAX_TILES);

        // The screen center first (foveated), not the tile nearest to the camera
        let (min, max) = tiles[0].bounds();

        assert!((min.x..max.x).contains(&c.center.x) && (min.y..max.y).contains(&c.center.y));
    }

    #[test]
    fn a_reach_leaves_out_the_horizon() {
        let c = camera(16.0, 65.0);
        let view = c.view();
        let all = super::select(&view, 0, 18, 1024.0);
        let near = super::select_within(&view, 0, 18, 1024.0, 3.0);

        // The far tiles left out, those near the camera kept
        assert!(near.len() < all.len(), "{} of {}", near.len(), all.len());
        assert!(near.iter().all(|s| all.iter().any(|a| a.tile == s.tile)));
        assert_eq!(near[0].tile, all[0].tile);

        // Seen from above, every tile is about as far as the center: nothing left out
        let above = camera(16.0, 0.0).view();

        assert_eq!(
            super::select_within(&above, 0, 18, 1024.0, 3.0).len(),
            super::select(&above, 0, 18, 1024.0).len()
        );
    }

    #[test]
    fn screen_center_loads_first() {
        let c = camera(14.0, 0.0);
        let selected = super::select(&c.view(), 0, 19, 362.0);
        let first = selected[0].tile.bounds();

        assert!((first.0.x..first.1.x).contains(&c.center.x) && (first.0.y..first.1.y).contains(&c.center.y));
        assert!(selected[0].central);
        // The screen corners are outside the fovea
        assert!(selected.iter().any(|s| !s.central));

        let central = selected.iter().filter(|s| s.central).count();

        assert!(central < selected.len() / 2, "{central} of {}", selected.len());
    }

    #[test]
    fn a_tile_split_stays_split_near_its_size() {
        // Seen from above, a tile of level 15 measures 362 px at zoom 14.5: past it, split whatever came before (never
        // coarser than a fresh selection); back under it, its children stay until it measures 362 px over 1.15 (zoom
        // 14.3)
        let level = |zoom: f64, previous: &Previous| {
            let c = camera(zoom, 0.0);
            let tiles = super::select_lifted(
                &c.view(),
                (0, 19),
                362.0,
                f64::INFINITY,
                (&ReliefTops::default(), previous),
            );
            let center = tiles.iter().find(|s| contains(s.tile, c.center)).unwrap().tile.z;
            let mut held = Previous::default();

            held.hold(tiles.iter().map(|s| s.tile));

            (center, held)
        };
        let (fresh_under, under) = level(14.45, &Previous::default());
        let (fresh_past, past) = level(14.55, &Previous::default());

        assert_eq!((fresh_under, fresh_past), (15, 16));
        assert_eq!(level(14.55, &under).0, 16);
        assert_eq!(level(14.45, &past).0, 16);
        assert_eq!(level(14.35, &past).0, 16);
        assert_eq!(level(14.25, &past).0, 15);
    }

    #[test]
    fn max_zoom_caps_the_levels() {
        let c = camera(20.0, 0.0);

        assert!(select(&c.view(), 0, 17, 362.0).iter().all(|t| t.z == 17));
    }

    #[test]
    fn tiles_cover_the_screen_center() {
        let c = camera(13.4, 45.0);
        let tiles = select(&c.view(), 0, 19, 362.0);

        assert!(tiles.iter().any(|t| {
            let (min, max) = t.bounds();
            (min.x..max.x).contains(&c.center.x) && (min.y..max.y).contains(&c.center.y)
        }));
    }

    #[test]
    fn layer_too_fine_for_the_view_is_skipped() {
        // Hillshade (from zoom 6) on a view of the whole of Europe: nothing rather than hundreds of tiny tiles
        let c = camera(3.0, 0.0);

        assert_eq!(select(&c.view(), 6, 17, 362.0).len(), 0);
        assert_ne!(select(&camera(5.5, 0.0).view(), 6, 17, 362.0).len(), 0);
    }

    #[test]
    fn globe_shows_the_near_side_only() {
        let mut c = camera(1.5, 0.0);

        c.globe = true;

        let tiles = select(&c.view(), 0, 19, 362.0);

        assert!(!tiles.is_empty() && tiles.len() < 64, "{}", tiles.len());
        assert!(tiles.iter().all(|t| t.z >= GLOBE_MIN_Z));

        // Nothing on the far side: tropics beyond 125° of longitude from France (near the north pole, every
        // longitude faces the camera)
        let far = tiles.iter().filter(|t| {
            let (min, max) = t.bounds();
            let (x, y) = (f64::midpoint(min.x, max.x), f64::midpoint(min.y, max.y));

            !(0.15..0.85).contains(&x) && (0.4..0.6).contains(&y) && t.z >= 3
        });
        let far: Vec<_> = far.collect();

        assert!(far.is_empty(), "{far:?}");
    }

    #[test]
    fn levels_past_31_do_not_overflow() {
        let c = camera(3.0, 0.0);

        assert_eq!(select(&c.view(), 40, 255, 362.0), Vec::<TileId>::new());
        assert!(
            select(&camera(25.0, 0.0).view(), 0, 255, 362.0)
                .iter()
                .all(|t| t.z <= MAX_Z)
        );
    }

    #[test]
    fn globe_and_mercator_agree_when_zoomed_in() {
        let mut c = camera(12.0, 30.0);
        let flat = select(&c.view(), 0, 19, 362.0);

        c.globe = true;
        assert_eq!(flat, select(&c.view(), 0, 19, 362.0));
    }

    #[test]
    fn what_is_drawn_is_left_out_of_the_tiles_round_it() {
        let drawn: HashSet<TileId> = [TileId::new(3, 2, 2), TileId::new(4, 6, 6)].into_iter().collect();
        let tiles = [TileId::new(2, 1, 1), TileId::new(2, 0, 0), TileId::new(4, 4, 5)];
        let mut out = uncovered(&tiles, &drawn, 2);

        out.sort();
        // (2,1,1) holds (3,2,2) drawn and (4,6,6) inside (3,3,3): its other children, (3,3,3)'s other children;
        // (2,0,0) none drawn: whole; (4,4,5) inside (3,2,2) drawn: left out
        let mut expected = vec![
            TileId::new(2, 0, 0),
            TileId::new(3, 3, 2),
            TileId::new(3, 2, 3),
            TileId::new(4, 7, 6),
            TileId::new(4, 6, 7),
            TileId::new(4, 7, 7),
        ];

        expected.sort();
        assert_eq!(out, expected);
    }
}
