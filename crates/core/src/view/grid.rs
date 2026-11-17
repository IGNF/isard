//! The tiling of a projected plane: an OGC 2D tile matrix set in a projection a flat view draws (Lambert-93, the CC
//! zones, UTM…), its matrices halving from one level to the next from one origin, as the Géoplateforme's `2154_*` sets
//! are. Its tiles are `TileId`s of a quadtree over the normalised plane: level 0 one tile `side` metres across from the
//! top-left `origin`, `u` east and `v` south from 0 to 1. In a view whose plane is the grid's projection, a place of
//! the grid is an affine function of where it stands on the view's plane: a tile is a square there, drawn without
//! being reprojected.

use super::camera::{FOV, Plane, PlaneFrame, ReliefTops, View, lon_lat, mercator};
use super::tiles::{FAR_COARSENING, FOVEA, MAX_TILES, MAX_Z, Previous, Selected, TileId, in_frustum};
use glam::{DVec2, DVec3};

/// Earth's circumference at the equator (metres, WGS 84): a Mercator tile of level `z` spans it over `2^z`, times the
/// cosine of its latitude on the ground
const EQUATOR: f64 = 40_075_016.686;

/// A tile matrix set of a projected plane whose matrices halve from one origin
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grid {
    /// The projection of its tiles
    pub plane: Plane,
    /// The top-left corner of its tiles (easting, northing, metres)
    pub origin: DVec2,
    /// The side of its level 0's one tile (metres): a tile of level `z` is `side / 2^z` across
    pub side: f64,
}

impl Grid {
    /// The grid of a projection, its top-left `origin` and its level 0's tile `side` (metres)
    #[must_use]
    pub fn new(plane: Plane, origin: DVec2, side: f64) -> Self {
        Self { plane, origin, side }
    }

    /// The normalised place (`u` east, `v` south, level 0's tile from 0 to 1) of an easting and northing
    #[must_use]
    pub fn normalised(&self, metres: DVec2) -> DVec2 {
        DVec2::new(metres.x - self.origin.x, self.origin.y - metres.y) / self.side
    }

    /// The easting and northing of a normalised place
    #[must_use]
    pub fn metres(&self, u: DVec2) -> DVec2 {
        DVec2::new(self.origin.x + u.x * self.side, self.origin.y - u.y * self.side)
    }

    /// The normalised place of a Mercator point (0 to 1, y south)
    #[must_use]
    pub fn from_mercator(&self, m: DVec2) -> DVec2 {
        let g = lon_lat(m);

        self.normalised(self.plane.forward(g.x, g.y))
    }

    /// The Mercator point of a normalised place
    #[must_use]
    pub fn to_mercator(&self, u: DVec2) -> DVec2 {
        let g = self.plane.inverse(self.metres(u));

        mercator(g.x, g.y)
    }

    /// The tile of level `z` holding a normalised place; None out of the grid
    #[must_use]
    pub fn tile_at(&self, u: DVec2, z: u8) -> Option<TileId> {
        let n = f64::from(1u32 << z);
        let (x, y) = ((u.x * n).floor(), (u.y * n).floor());

        (x >= 0.0 && y >= 0.0 && x < n && y < n).then(|| TileId::new(z, x as u32, y as u32))
    }

    /// Whether a view's plane is the grid's projection: its tiles then squares on the plane, drawn as they are
    #[must_use]
    pub fn is_native_in(&self, frame: Option<&PlaneFrame>) -> bool {
        frame.is_some_and(|f| f.plane() == self.plane)
    }

    /// The affine map from the normalised grid to a view's plane whose projection is the grid's (pixels, x east, y
    /// south, from the view's center): `p = u * scale + offset`, the same scale on both axes. None for another plane
    #[must_use]
    pub fn on_plane(&self, frame: &PlaneFrame) -> Option<(f64, DVec2)> {
        if frame.plane() != self.plane {
            return None;
        }

        let ppm = frame.pixels_per_metre();
        let center = frame.center();

        Some((
            self.side * ppm,
            DVec2::new(self.origin.x - center.x, center.y - self.origin.y) * ppm,
        ))
    }
}

impl Grid {
    /// The tiles of the grid a view draws, by priority, as `tiles::select_lifted` chooses Mercator's: each about
    /// `tile_px` CSS pixels on screen (coarser far away), between levels `min_z` and `max_z`, toward the horizon no
    /// farther than `reach` times the center's distance, lifted to the relief's top under them (`tops`, of Mercator
    /// tiles), held to the previous selection (`previous`). For a view whose plane is the grid's projection only (none
    /// for another): a tile is then a flat rectangle on the plane, its corners all it takes to know whether the
    /// frustum holds it
    #[must_use]
    pub fn select(
        &self,
        view: &View,
        (min_z, max_z): (u8, u8),
        tile_px: f64,
        reach: f64,
        (tops, previous): (&ReliefTops, &Previous),
    ) -> Vec<Selected> {
        let Some((scale, offset)) = view.plane.as_ref().and_then(|frame| self.on_plane(frame)) else {
            return Vec::new();
        };
        let (min_z, max_z) = (min_z.min(MAX_Z), max_z.min(MAX_Z));
        let center = self.from_mercator(view.center);
        let axis = PlaneAxis::new(view, (scale, offset));
        let mut out = Vec::new();
        let mut stack = vec![TileId::new(0, 0, 0)];

        while let Some(tile) = stack.pop() {
            let top = self.top(tile, tops).map_or(0.0, |h| h * view.vertical);
            let Some((apparent, distance, angle)) = measure(view, tile, (scale, offset), &axis, top) else {
                continue;
            };
            let far = distance / view.center_distance;

            if far > reach {
                continue;
            }

            let (min, max) = tile.bounds();
            let holds_center = (min.x..max.x).contains(&center.x) && (min.y..max.y).contains(&center.y);
            let refine = if tile.z < min_z {
                // Below the layer's first level: down only if that level would be about the right size, as in
                // Mercator's selection
                let first = 2f64.powi(i32::from(min_z - tile.z));

                apparent / first > tile_px / 2.0
                    || (holds_center && scale / 2f64.powi(i32::from(min_z)) > tile_px / 2.0)
            } else {
                tile.z < max_z && apparent > tile_px * far.clamp(1.0, FAR_COARSENING) * previous.margin(tile)
            };

            if refine && out.len() + stack.len() < MAX_TILES {
                stack.extend(tile.children());
            } else if tile.z >= min_z {
                out.push(Selected {
                    tile,
                    priority: distance * (1.0 + 3.0 * angle / (FOV / 2.0)),
                    central: angle <= FOVEA,
                });
            }
        }
        out.sort_by(|p, q| p.priority.total_cmp(&q.priority));

        out
    }

    /// The highest ground under a tile of the grid (metres), from the Mercator tiles of about its size under its
    /// corners and its middle (`tops` knows Mercator's); None without relief there
    fn top(&self, tile: TileId, tops: &ReliefTops) -> Option<f64> {
        if tops.is_empty() {
            return None;
        }

        let (min, max) = tile.bounds();
        let middle = (min + max) / 2.0;
        let latitude = lon_lat(self.to_mercator(middle)).y.to_radians();
        // The Mercator level whose tiles are about this one's size on the ground there
        let metres = self.side / 2f64.powi(i32::from(tile.z));
        let z = (EQUATOR * latitude.cos() / metres)
            .log2()
            .round()
            .clamp(0.0, f64::from(MAX_Z)) as u8;
        let n = f64::from(1u32 << z);

        [min, DVec2::new(max.x, min.y), DVec2::new(min.x, max.y), max, middle]
            .into_iter()
            .filter_map(|u| {
                let m = self.to_mercator(u);

                (m.is_finite() && (0.0..1.0).contains(&m.y))
                    .then(|| tops.top(TileId::new(z, (m.x.rem_euclid(1.0) * n) as u32, (m.y * n) as u32)))
                    .flatten()
            })
            .reduce(f64::max)
    }
}

/// Points sampled along each edge of a Mercator tile for its footprint in a grid: the projection bends its edges a
/// little (the meridians converge, the parallels curve), the box of their images holding the whole tile with a margin
const FOOTPRINT_SAMPLES: u32 = 5;

impl Grid {
    /// The box (the grid's normalised units) holding a Mercator tile, from points along its edges and a margin of a
    /// hundredth of its size; None for a tile whose points the projection does not reach
    #[must_use]
    pub fn footprint(&self, tile: TileId) -> Option<(DVec2, DVec2)> {
        let (min, max) = tile.bounds();
        let n = FOOTPRINT_SAMPLES - 1;
        let along = |k: u32| f64::from(k) / f64::from(n);
        let edge = (0..=n).flat_map(|k| {
            let t = along(k);

            [
                DVec2::new(min.x + (max.x - min.x) * t, min.y),
                DVec2::new(min.x + (max.x - min.x) * t, max.y),
                DVec2::new(min.x, min.y + (max.y - min.y) * t),
                DVec2::new(max.x, min.y + (max.y - min.y) * t),
            ]
        });
        let (a, b) = edge
            .map(|m| self.from_mercator(m))
            .try_fold((DVec2::INFINITY, DVec2::NEG_INFINITY), |(a, b), u| {
                u.is_finite().then(|| (a.min(u), b.max(u)))
            })?;
        let margin = (b - a) * 0.01;

        Some((a - margin, b + margin))
    }

    /// The level of the finest of `plan`'s tiles (the grid's tiles the view draws) over a footprint, the level its
    /// window over that ground tile takes; None where the plan has none
    #[must_use]
    pub fn finest_over(&self, (min, max): (DVec2, DVec2), plan: &[TileId]) -> Option<u8> {
        plan.iter()
            .filter(|tile| {
                let (a, b) = tile.bounds();

                a.x < max.x && b.x > min.x && a.y < max.y && b.y > min.y
            })
            .map(|tile| tile.z)
            .max()
    }
}

/// The view's axis met with its plane: where it meets the ground (pixels on the plane, at the center's altitude),
/// None looking above the horizon
struct PlaneAxis {
    direction: DVec3,
    ground: Option<DVec2>,
}

impl PlaneAxis {
    fn new(view: &View, (scale, offset): (f64, DVec2)) -> Self {
        let near = view.inverse.project_point3(DVec3::new(0.0, 0.0, -1.0));
        let direction = (view.inverse.project_point3(DVec3::new(0.0, 0.0, 1.0)) - near).normalize();
        let t = (view.lift - near.z) / direction.z;
        // In the grid's normalised units
        let ground = (direction.z < 0.0).then(|| ((near + direction * t).truncate() - offset) / scale);

        Self { direction, ground }
    }
}

/// Size on screen (CSS pixels), distance to the camera and angle from the view axis (radians) of a tile of the grid in
/// view, its rectangle on the plane `p = u * scale + offset` at the center's altitude, lifted to `top` (pixels); None
/// out of view
fn measure(
    view: &View,
    tile: TileId,
    (scale, offset): (f64, DVec2),
    axis: &PlaneAxis,
    top: f64,
) -> Option<(f64, f64, f64)> {
    let (min, max) = tile.bounds();
    let corners =
        [min, DVec2::new(max.x, min.y), DVec2::new(min.x, max.y), max].map(|u| (u * scale + offset).extend(view.lift));
    // From the plane under the center's altitude up to the highest ground: a valley at the center, summits round it
    let highest = (2.0 * view.lift).max(top) - view.lift;
    let mut column = [DVec3::ZERO; 12];

    for (k, rise) in [-view.lift, 0.0, highest].into_iter().enumerate() {
        for (i, c) in corners.iter().enumerate() {
            column[k * 4 + i] = *c + DVec3::new(0.0, 0.0, rise);
        }
    }
    if !in_frustum(view, &column) {
        return None;
    }

    // The rectangle's point nearest to the eye
    let (a, b) = (corners[0].truncate(), corners[3].truncate());
    let nearest = DVec2::new(
        view.eye.x.clamp(a.x.min(b.x), a.x.max(b.x)),
        view.eye.y.clamp(a.y.min(b.y), a.y.max(b.y)),
    );
    let distance = (nearest.extend(view.lift) - view.eye).length().max(1e-9);
    let angle = if axis
        .ground
        .is_some_and(|g| (min.x..max.x).contains(&g.x) && (min.y..max.y).contains(&g.y))
    {
        0.0
    } else {
        corners
            .iter()
            .map(|p| (*p - view.eye).normalize().dot(axis.direction).clamp(-1.0, 1.0).acos())
            .fold(f64::INFINITY, f64::min)
    };
    let side = (max.x - min.x) * scale;
    let apparent = if view.orthographic {
        side
    } else {
        side * view.center_distance / distance
    };

    Some((apparent, distance, angle))
}

#[cfg(test)]
mod tests {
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
}
