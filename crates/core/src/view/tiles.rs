//! Tile selection: a quadtree walk that keeps the tiles inside the view frustum (and in front of the horizon on the
//! globe) and refines each one until it covers about `tile_px` CSS pixels on screen. Under a tilted camera, nearby
//! tiles get fine and the horizon stays coarse; past the screen center's distance, a tile may grow larger on screen
//! the farther it is (up to `FAR_COARSENING` times): what lies toward the horizon, seen at a grazing angle and in the
//! fog, takes fewer tiles (some 40 % fewer at 70°), and the pool of a layer holds the view.
//!
//! Tiles are tested through a grid of sample points projected like the GPU does (plane, sphere or a blend), so the
//! same code serves both projections.

use crate::view::camera::{ReliefTops, View};
use glam::{DVec2, DVec3, DVec4};
use std::collections::HashSet;
use std::hash::BuildHasher;

/// A Web Mercator tile (XYZ scheme): level `z`, column `x` from the west, row `y` from the north
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TileId {
    /// Level: the world is `2^z` tiles across
    pub z: u8,
    /// Column, 0 at longitude -180°
    pub x: u32,
    /// Row, 0 at the north edge of Mercator
    pub y: u32,
}

impl TileId {
    /// The tile `z/x/y` (not checked against the level)
    #[must_use]
    pub fn new(z: u8, x: u32, y: u32) -> Self {
        Self { z, x, y }
    }

    /// Mercator bounds: (min, max)
    #[must_use]
    pub fn bounds(self) -> (DVec2, DVec2) {
        let n = f64::from(1u32 << self.z);
        let min = DVec2::new(f64::from(self.x), f64::from(self.y)) / n;

        (min, min + DVec2::splat(1.0 / n))
    }

    /// The tile one level up holding this one, None at level 0
    #[must_use]
    pub fn parent(self) -> Option<Self> {
        (self.z > 0).then(|| Self::new(self.z - 1, self.x / 2, self.y / 2))
    }

    /// The tile itself if at level `z` or coarser, else its ancestor at level `z`
    #[must_use]
    pub(crate) fn at_most(self, z: u8) -> Self {
        let mut ancestor = self;

        while ancestor.z > z {
            ancestor = ancestor.parent().unwrap_or(ancestor);
        }

        ancestor
    }

    /// The four tiles one level down: north-west, north-east, south-west, south-east
    #[must_use]
    pub fn children(self) -> [Self; 4] {
        let (z, x, y) = (self.z + 1, self.x * 2, self.y * 2);

        [
            Self::new(z, x, y),
            Self::new(z, x + 1, y),
            Self::new(z, x, y + 1),
            Self::new(z, x + 1, y + 1),
        ]
    }

    /// Whole worlds to add to x so that the tile is drawn on the copy of the world nearest to the center
    #[must_use]
    pub fn shift(self, center: DVec2) -> f64 {
        let (min, max) = self.bounds();

        -(f64::midpoint(min.x, max.x) - center.x).round()
    }
}

/// Upper bound on the tiles of one selection
pub(crate) const MAX_TILES: usize = 400;
/// How much larger on screen than `tile_px` a far tile may stay: its distance over the screen center's, up to this
pub(crate) const FAR_COARSENING: f64 = 2.0;
/// How far under its size a tile the previous selection split stays split (`Previous`): its children go back to it
/// under `tile_px` over this
const HYSTERESIS: f64 = 1.15;
/// Finest level a selection reaches
pub(crate) const MAX_Z: u8 = 30;
/// On the globe, tiles coarser than this are always split (they would be too curved for their mesh)
const GLOBE_MIN_Z: u8 = 2;

/// Half-angle of the foveated cone around the view axis (radians): tiles inside it load even while the camera moves
/// (Cesium's foveated loading)
pub const FOVEA: f64 = crate::view::camera::FOV * 0.3;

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
    let copies = view.copies();
    let axis = Axis::new(view);

    while let Some(tile) = stack.pop() {
        let Some((apparent, distance, angle)) = measure(view, tile, (&copies, &axis), tops) else {
            continue;
        };
        let far = distance / view.center_distance;

        if far > reach {
            continue;
        }

        let fine_enough = apparent <= tile_px * far.clamp(1.0, FAR_COARSENING) * previous.margin(tile);
        let refine = if tile.z < min_z {
            // Below the layer's first level: go down only if that level would be about the right size, as this tile
            // measures it, or at the view center, where a tile of that level has its size on the plane (large tiles of
            // the globe seen from a pitched camera have their samples far away, and measure too small)
            let first = 2f64.powi(i32::from(min_z - tile.z));

            apparent / first > tile_px / 2.0
                || (contains(tile, view.center) && view.world_size / 2f64.powi(i32::from(min_z)) > tile_px / 2.0)
        } else {
            tile.z < max_z && (!fine_enough || (globe && tile.z < GLOBE_MIN_Z))
        };

        if refine && out.len() + stack.len() < MAX_TILES {
            stack.extend(tile.children());
        } else if tile.z >= min_z {
            let priority = distance * (1.0 + 3.0 * angle / (crate::view::camera::FOV / 2.0));

            out.push(Selected {
                tile,
                priority,
                central: angle <= FOVEA,
            });
        }
    }
    out.sort_by(|p, q| p.priority.total_cmp(&q.priority));

    out
}

/// The view's axis, through the middle of the screen: its direction and the Mercator point where it meets the ground.
/// Toward the center for a camera turning round it; the way the eye looks for a first-person view, which stands above
/// its center
struct Axis {
    /// Unit vector from the eye (local frame)
    direction: DVec3,
    /// Where it meets the ground (the plane at the center's altitude; the center itself on the globe), None for an eye
    /// looking above the horizon
    ground: Option<DVec2>,
}

impl Axis {
    /// The axis of `view`
    fn new(view: &View) -> Self {
        let near = view.inverse.project_point3(DVec3::new(0.0, 0.0, -1.0));
        let direction = (view.inverse.project_point3(DVec3::new(0.0, 0.0, 1.0)) - near).normalize();
        // A camera turning round its center looks at it, on the plane as on the globe
        let ground = if view.globe.factor > 0.0 {
            Some(view.center)
        } else {
            let t = (view.lift - near.z) / direction.z;

            (direction.z < 0.0).then(|| view.plane_mercator((near + direction * t).truncate()))
        };

        Self { direction, ground }
    }
}

/// Whether a tile holds a Mercator point (on any copy of the world)
fn contains(tile: TileId, m: DVec2) -> bool {
    let (min, max) = tile.bounds();

    (min.x..max.x).contains(&m.x.rem_euclid(1.0)) && (min.y..max.y).contains(&m.y)
}

/// Size on screen (CSS pixels), distance to the camera and angle from the view axis (radians, of its point nearest
/// to the axis) of a visible tile, on its copy of the world nearest to the center or on another the view draws
/// (`copies`); None if out of view
fn measure(view: &View, tile: TileId, (copies, axis): (&[f64], &Axis), tops: &ReliefTops) -> Option<(f64, f64, f64)> {
    // Coarse tiles are large and curved: more samples
    let n = if tile.z < 4 { 5 } else { 3 };
    let (min, max) = tile.bounds();

    // A projected plane draws the longitudes near its central meridian only: a conic one wraps round its axis, the
    // others would cover the rest; a transverse one's series holds there
    if let Some(plane) = &view.plane
        && !crate::view::camera::reaches(&plane.plane(), min.x, max.x)
    {
        return None;
    }
    // The samples stand at the altitude of the camera's center (`view.lift`, its ground's: 0 without relief or over
    // the sea), for the size and the distance
    let up = DVec3::new(0.0, 0.0, view.lift);
    let samples = |shift: f64| {
        let mut points = [DVec3::ZERO; 25];

        for j in 0..n {
            for i in 0..n {
                let t = DVec2::new(i as f64, j as f64) / (n - 1) as f64;

                points[j * n + i] = view.position(min + (max - min) * t, shift) + up;
            }
        }

        points
    };
    // On the globe, the tiles of the first levels are split whatever they measure: their samples, a quarter of the
    // world apart, can all lie beyond one plane of the frustum, or out of the cap the camera sees, while the sphere
    // bulging between them is in view
    let coarse = view.globe.factor > 0.0 && tile.z < GLOBE_MIN_Z;
    let nearest = tile.shift(view.center);
    let (shift, points) = std::iter::once(0.0)
        .chain(copies.iter().copied())
        .map(|copy| (nearest + copy, samples(nearest + copy)))
        .find(|(shift, points)| coarse || visible(view, tile, *shift, &points[..n * n], (up, tops)))?;
    let points = &points[..n * n];

    // Longest side between neighbouring samples, scaled to the whole tile
    let mut side = 0f64;

    for j in 0..n {
        for i in 0..n {
            let p = points[j * n + i];

            if i + 1 < n {
                side = side.max(p.distance(points[j * n + i + 1]));
            }

            if j + 1 < n {
                side = side.max(p.distance(points[(j + 1) * n + i]));
            }
        }
    }

    let distance = points
        .iter()
        .map(|p| p.distance(view.eye))
        .fold(f64::INFINITY, f64::min)
        .max(1e-9);
    // The tile's nearest point may be well inside it: the camera can stand right above a large tile
    let distance = distance.min(nearest_on_plane(view, min, max, shift));
    let angle = if axis
        .ground
        .is_some_and(|g| (min.x..max.x).contains(&g.x) && (min.y..max.y).contains(&g.y))
    {
        0.0
    } else {
        points
            .iter()
            .map(|p| (*p - view.eye).normalize().dot(axis.direction).clamp(-1.0, 1.0).acos())
            .fold(f64::INFINITY, f64::min)
    };

    // Through parallel rays, as large far as near: at the scale of the center
    let scale = if view.orthographic {
        1.0
    } else {
        view.center_distance / distance
    };

    Some((side * (n - 1) as f64 * scale, distance, angle))
}

/// Whether the samples of a tile, and on the globe its point nearest to the one under the camera, are in the frustum
/// and in front of the horizon. Lifted, the tile counts as visible if any of 0, the altitude of the camera's center
/// or the highest of twice that and the relief's top under the tile (`tops`) is: a valley at the center
/// with summits round it (the relief's top unknown, twice the center's); a center at sea level over flat ground tests
/// sea level only. On the globe, the samples are tested raised by the sphere's bulge between them too (`bulge`)
fn visible(view: &View, tile: TileId, shift: f64, points: &[DVec3], (up, tops): (DVec3, &ReliefTops)) -> bool {
    let mut samples = [DVec3::ZERO; 52];

    samples[..points.len()].copy_from_slice(points);

    let mut count = points.len();

    if view.globe.factor > 0.0 {
        samples[count] = nearest_under(view, tile, shift) + up;
        count += 1;

        let rise = bulge(view, points);

        // Under a pixel, nothing to add (the tiles past the first levels)
        if rise > 0.5 {
            let center = view.sphere_center();

            for k in 0..count {
                let p = samples[k];

                samples[count + k] = p + (p - center).normalize_or_zero() * rise;
            }
            count *= 2;
        }
    }

    let samples = &samples[..count];
    // The tile's highest ground, in the local frame (pixels): the summits that rise into view from under its edge
    let top = tops.top(tile).map_or(0.0, |h| h * view.vertical);
    let in_view = if view.lift == 0.0 && top <= 0.0 {
        in_frustum(view, samples)
    } else {
        let mut column = [DVec3::ZERO; 156];
        // From 0, at the center's altitude (where the samples stand), up to the highest
        let highest = (2.0 * view.lift).max(top) - view.lift;

        for (k, layer) in [-view.lift, 0.0, highest]
            .into_iter()
            .zip(column.chunks_exact_mut(count))
        {
            for (q, p) in layer.iter_mut().zip(samples) {
                *q = *p + DVec3::new(0.0, 0.0, k);
            }
        }

        in_frustum(view, &column[..count * 3])
    };

    in_view && (view.globe.factor < 0.999 || samples.iter().any(|p| view.faces_camera(*p)))
}

/// How far the sphere rises above the samples of a tile between them (pixels, twice the sagitta of the longest
/// diagonal of the grid's cells, blended with the plane): the frustum test of the samples alone is not conservative on
/// the globe. A tile of the first levels seen from close and pitched, its samples hundreds of kilometres apart, can
/// have them all past the bottom plane of the frustum while the sphere bulging between them comes into view there:
/// the ground under the bottom edge of the screen was left out, whole tiles of the background showing through
fn bulge(view: &View, points: &[DVec3]) -> f64 {
    let n = (points.len() as f64).sqrt().round() as usize;
    let mut diagonal = 0f64;

    for j in 0..n.saturating_sub(1) {
        for i in 0..n - 1 {
            let (a, b) = (points[j * n + i], points[j * n + i + 1]);
            let (c, d) = (points[(j + 1) * n + i], points[(j + 1) * n + i + 1]);

            diagonal = diagonal.max(a.distance(d)).max(b.distance(c));
        }
    }

    // Sagitta of a chord: its length squared over 8 radii; twice it, as the raised samples' hull passes a little
    // under the sphere's top between them
    view.globe.factor * diagonal * diagonal / (4.0 * view.globe.radius)
}

/// The tile's point nearest to the one under the camera (local frame). The samples of a coarse tile are far apart
/// (a quarter of the world for the root): from a camera close to the sphere, the cap it sees may lie between them
/// all, and the whole quadtree would be culled.
fn nearest_under(view: &View, tile: TileId, shift: f64) -> DVec3 {
    let under = view.sphere_to_mercator(view.eye);
    let (min, max) = tile.bounds();
    // The copy of the world of the tile
    let x = under.x + (f64::midpoint(min.x, max.x) - under.x).round();

    view.position(DVec2::new(x.clamp(min.x, max.x), under.y.clamp(min.y, max.y)), shift)
}

/// Distance from the camera to the tile's rectangle on the plane (exact for the Mercator plane, a bound otherwise: on
/// a conic plane, the box of its corners)
fn nearest_on_plane(view: &View, min: DVec2, max: DVec2, shift: f64) -> f64 {
    if view.globe.factor > 0.0 {
        return f64::INFINITY;
    }

    let corners = [min, DVec2::new(max.x, min.y), DVec2::new(min.x, max.y), max].map(|m| view.position(m, shift));
    let a = corners.iter().fold(DVec3::INFINITY, |a, c| a.min(*c));
    let b = corners.iter().fold(DVec3::NEG_INFINITY, |b, c| b.max(*c));
    let nearest = DVec2::new(view.eye.x.clamp(a.x, b.x), view.eye.y.clamp(a.y, b.y));

    (DVec3::new(nearest.x, nearest.y, view.lift) - view.eye).length()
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

/// Conservative test of sample points against the frustum: out only if all are beyond the same plane
pub(crate) fn in_frustum(view: &View, points: &[DVec3]) -> bool {
    in_planes(view, points, ALL_PLANES)
}

/// The frustum's planes in the view's local frame, normalized, inside when `dot(n, p) + w >= 0`: left, right,
/// bottom, top, near, far (what the 3D Tiles and point cloud traversals test bounding spheres against)
#[must_use]
pub fn frustum_planes(view: &View) -> [DVec4; 6] {
    let m = view.view_proj.transpose();
    let (r0, r1, r2, r3) = (m.x_axis, m.y_axis, m.z_axis, m.w_axis);

    [r3 + r0, r3 - r0, r3 + r1, r3 - r1, r3 + r2, r3 - r2].map(|p| p / p.truncate().length())
}

/// The six planes of the frustum (`in_planes`): left, right, bottom, top, near, far
pub(crate) const ALL_PLANES: u8 = 0b11_1111;
/// The frustum's planes but the far one
pub(crate) const NO_FAR_PLANE: u8 = 0b01_1111;

/// `in_planes`, and whether every point is inside all of `planes`: a block of a quadtree whose points are all inside
/// is in view whole, nothing in it to test again
pub(crate) fn planes_cover(view: &View, points: &[DVec3], planes: u8) -> (bool, bool) {
    // One bit per plane, kept while every point is beyond it; and the planes some point is beyond
    let mut outside = planes;
    let mut crossed = 0;

    for p in points {
        let c = view.view_proj * p.extend(1.0);
        let bits = (u8::from(c.x < -c.w)
            | u8::from(c.x > c.w) << 1
            | u8::from(c.y < -c.w) << 2
            | u8::from(c.y > c.w) << 3
            | u8::from(c.z < -c.w) << 4
            | u8::from(c.z > c.w) << 5)
            & planes;

        outside &= bits;
        crossed |= bits;
    }

    (outside == 0, crossed == 0)
}

/// `in_frustum` against some of the frustum's planes (one bit each, `ALL_PLANES`)
pub(crate) fn in_planes(view: &View, points: &[DVec3], planes: u8) -> bool {
    // One bit per plane, kept while every point is beyond it
    let mut outside = planes;

    for p in points {
        let c = view.view_proj * p.extend(1.0);
        let bits = u8::from(c.x < -c.w)
            | u8::from(c.x > c.w) << 1
            | u8::from(c.y < -c.w) << 2
            | u8::from(c.y > c.w) << 3
            | u8::from(c.z < -c.w) << 4
            | u8::from(c.z > c.w) << 5;

        outside &= bits;

        if outside == 0 {
            return true;
        }
    }

    false
}

#[cfg(test)]
mod tests;
