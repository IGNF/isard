//! Tile selection: a quadtree walk that keeps the tiles inside the view frustum (and in front of the horizon on the
//! globe) and refines each one until it covers about `tile_px` CSS pixels on screen. Under a tilted camera, nearby
//! tiles get fine and the horizon stays coarse; past the screen center's distance, a tile may grow larger on screen
//! the farther it is (up to `FAR_COARSENING` times): what lies toward the horizon, seen at a grazing angle and in the
//! fog, takes fewer tiles (some 40 % fewer at 70°), and the pool of a layer holds the view.
//!
//! Tiles are tested through a grid of sample points projected like the GPU does (plane, sphere or a blend), so the
//! same code serves both projections.

use glam::{DVec2, DVec3, DVec4};
use isard_map::camera::View;
use std::collections::HashMap;
use std::collections::HashSet;
use std::hash::BuildHasher;

/// The highest ground of the relief loaded under each tile (metres, as drawn: exaggerated), its ancestors holding
/// the highest of theirs: a tile's selection lifts it to its own, or to its nearest ancestor's (`top`;
/// `tiles::select_lifted`). Made again when the relief changes
#[derive(Clone, Debug, Default)]
pub struct ReliefTops(std::sync::Arc<HashMap<TileId, f32>>);

impl ReliefTops {
    /// Of each tile's top (`raster::cache::Cache::tops`)
    #[must_use]
    pub fn new(tops: HashMap<TileId, f32>) -> Self {
        Self(tops.into())
    }

    /// Whether no tile has a top (no relief loaded)
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Whether `other` is these very tops (a copy of them), not tops made again since
    #[must_use]
    pub fn is_same(&self, other: &Self) -> bool {
        std::sync::Arc::ptr_eq(&self.0, &other.0)
    }

    /// The highest ground under `tile` known: its own, else its nearest ancestor's; None without relief there
    #[must_use]
    pub fn top(&self, tile: TileId) -> Option<f64> {
        std::iter::successors(Some(tile), |t| t.parent()).find_map(|t| self.0.get(&t).map(|&h| f64::from(h)))
    }
}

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
pub const GLOBE_MIN_Z: u8 = 2;

/// Half-angle of the foveated cone around the view axis (radians): tiles inside it load even while the camera moves
/// (Cesium's foveated loading)
pub const FOVEA: f64 = isard_graphic_engine::renderer::view::FOV * 0.3;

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

/// How a view sees one tile (`TileMeasure::measure`)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SeenTile {
    /// Its size on screen (CSS pixels, its longest side between its samples)
    pub apparent: f64,
    /// That size as the selection weighs it: past the screen center's distance, divided by its distance over the
    /// center's, up to `FAR_COARSENING` (the far tiles stay coarser)
    pub size: f64,
    /// The order it loads in, the lowest first: its distance to the camera, raised away from the screen center
    pub priority: f64,
    /// Inside the foveated cone
    pub central: bool,
}

/// What a view measures every tile with: the copies of the world it draws, its axis, the relief's tops, its reach.
/// Made once per view, for the tile selection (`select_lifted`) and the vector tiles' streaming traversal
/// (`isard_engine::vector_tiles`)
pub struct TileMeasure<'a> {
    view: &'a View,
    copies: Vec<f64>,
    axis: Axis,
    tops: &'a ReliefTops,
    reach: f64,
}

impl<'a> TileMeasure<'a> {
    /// The measure of `view`, its tiles lifted to the relief's `tops`, none farther toward the horizon than `reach`
    /// times the screen center's distance
    #[must_use]
    pub fn new(view: &'a View, tops: &'a ReliefTops, reach: f64) -> Self {
        Self {
            view,
            copies: view.copies(),
            axis: Axis::new(view),
            tops,
            reach,
        }
    }

    /// How the view sees `tile`; None out of view or past the reach
    #[must_use]
    pub fn measure(&self, tile: TileId) -> Option<SeenTile> {
        let (apparent, distance, angle) = measure(self.view, tile, (&self.copies, &self.axis), self.tops)?;
        let far = distance / self.view.center_distance;

        if far > self.reach {
            return None;
        }

        Some(SeenTile {
            apparent,
            size: apparent / far.clamp(1.0, FAR_COARSENING),
            priority: distance * (1.0 + 3.0 * angle / (isard_graphic_engine::renderer::view::FOV / 2.0)),
            central: angle <= FOVEA,
        })
    }

    /// Whether the view is the globe's, whose tiles above `GLOBE_MIN_Z` are always split
    #[must_use]
    pub fn on_globe(&self) -> bool {
        self.view.globe.factor > 0.0
    }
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
        && !isard_map::camera::reaches(&plane.plane(), min.x, max.x)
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
    fn through_parallel_rays_far_tiles_measure_as_near_ones() {
        let mut camera = isard_map::camera::Camera::new(2.35, 48.85, 14.0);

        camera.width = 1200.0;
        camera.height = 800.0;
        camera.pitch = 60.0;

        let mut sizes = |orthographic: bool| {
            camera.orthographic = orthographic;

            let view = camera.view();
            let center = view.center * 16384.0;
            let at = |dy: f64| TileId::new(14, center.x as u32, (center.y + dy) as u32);

            (
                measure(&view, at(1.0), (&[], &Axis::new(&view)), &ReliefTops::default()).map(|m| m.0),
                measure(&view, at(-1.0), (&[], &Axis::new(&view)), &ReliefTops::default()).map(|m| m.0),
            )
        };
        let (near, far) = sizes(false);

        assert!(near.unwrap() > 1.2 * far.unwrap());

        let (near, far) = sizes(true);

        assert!((near.unwrap() - far.unwrap()).abs() < 0.1 * near.unwrap());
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

        let tops = crate::view::tiles::ReliefTops::new(tops);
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
