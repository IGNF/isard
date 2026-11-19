//! The tiling of a projected plane: an OGC 2D tile matrix set in a projection a flat view draws (Lambert-93, the CC
//! zones, UTM…), its matrices halving from one level to the next from one origin, as the Géoplateforme's `2154_*` sets
//! are. Its tiles are `TileId`s of a quadtree over the normalised plane: level 0 one tile `side` metres across from the
//! top-left `origin`, `u` east and `v` south from 0 to 1. In a view whose plane is the grid's projection, a place of
//! the grid is an affine function of where it stands on the view's plane: a tile is a square there, drawn without
//! being reprojected.

use crate::view::camera::{FOV, PlaneFrame, ReliefTops, View, lon_lat, mercator};
use crate::view::tiles::{FAR_COARSENING, FOVEA, MAX_TILES, MAX_Z, Previous, Selected, TileId, in_frustum};
use glam::{DVec2, DVec3};
use isard_geodesy::projection::Projection;

/// Earth's circumference at the equator (metres, WGS 84): a Mercator tile of level `z` spans it over `2^z`, times the
/// cosine of its latitude on the ground
const EQUATOR: f64 = 40_075_016.686;

/// A tile matrix set of a projected plane whose matrices halve from one origin
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grid {
    /// The projection of its tiles
    pub plane: Projection,
    /// The top-left corner of its tiles (easting, northing, metres)
    pub origin: DVec2,
    /// The side of its level 0's one tile (metres): a tile of level `z` is `side / 2^z` across
    pub side: f64,
}

impl Grid {
    /// The grid of a projection, its top-left `origin` and its level 0's tile `side` (metres)
    #[must_use]
    pub fn new(plane: Projection, origin: DVec2, side: f64) -> Self {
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
mod tests;
