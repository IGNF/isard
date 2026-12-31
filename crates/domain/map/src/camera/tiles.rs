//! How a view sees the Web Mercator tiles: each tile measured through a grid of sample points projected as the GPU
//! projects them (the plane, the sphere or a blend, the flat views, the world's copies), lifted to the relief's tops,
//! kept inside the frustum and in front of the horizon on the globe; its size on screen, the order it loads in.
//! Past the screen center's distance a tile may grow larger on screen the farther it is (up to `FAR_COARSENING`
//! times): what lies toward the horizon, seen at a grazing angle and in the fog, takes fewer tiles.
//!
//! `TileMeasure` is what the tiles' streaming traverses with (`isard_graphic_engine::streaming::View`).

use super::View;
use glam::{DVec2, DVec3};
use isard_graphic_engine::spatial::SpatialTree;
use isard_graphic_engine::streaming::{self, ALL_PLANES, Frustum, Measure};
use std::collections::HashMap;

/// How much larger on screen than `tile_px` a far tile may stay: its distance over the screen center's, up to this
pub const FAR_COARSENING: f64 = 2.0;
/// How much later a tile away from the view's axis loads: at the top edge of the screen it waits as if it were one plus
/// this many times as far, four times. isard's own
const EDGE_DELAY: f64 = 3.0;
/// The most points a tile is sampled at (5 by 5, for the coarse ones)
const MAX_SAMPLES: usize = 25;
/// The most points its visibility is tested with: the samples and its point nearest to the camera, on the ground, then
/// the same raised by the sphere's bulge
const MAX_RAISED_SAMPLES: usize = 2 * (MAX_SAMPLES + 1);
/// Those points at the lowest and at the highest altitude of the ground under the tile
const MAX_LIFTED_SAMPLES: usize = 2 * MAX_RAISED_SAMPLES;
/// On the globe, tiles coarser than this are always split (they would be too curved for their mesh)
pub const GLOBE_MIN_Z: u8 = 2;

/// The highest ground of the relief loaded under each tile (metres, as drawn: exaggerated), its ancestors holding
/// the highest of theirs: a tile's selection lifts it to its own, or to its nearest ancestor's (`top`). With them the
/// lowest ground of each tile loaded (`lowest`). Made again when the relief changes
#[derive(Clone, Debug, Default)]
pub struct ReliefTops {
    tops: std::sync::Arc<HashMap<TileId, f32>>,
    lows: std::sync::Arc<HashMap<TileId, f32>>,
}

impl ReliefTops {
    /// Of each tile's top (`isard_map::ground::kept::KeptAltitudes::tops`), no lowest ground known
    #[must_use]
    pub fn new(tops: HashMap<TileId, f32>) -> Self {
        Self {
            tops: tops.into(),
            lows: std::sync::Arc::default(),
        }
    }

    /// The same, with the lowest ground of each tile loaded (`isard_map::ground::kept::KeptAltitudes::lows`)
    #[must_use]
    pub fn with_lows(self, lows: HashMap<TileId, f32>) -> Self {
        Self {
            lows: lows.into(),
            ..self
        }
    }

    /// The tops of flat ground: no tile has one. Lent to what reads tops where there is no relief (a layer updated on
    /// its own), made once
    #[must_use]
    pub fn flat() -> &'static Self {
        static FLAT: std::sync::OnceLock<ReliefTops> = std::sync::OnceLock::new();

        FLAT.get_or_init(Self::default)
    }

    /// Whether no tile has a top (no relief loaded)
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.tops.is_empty()
    }

    /// Whether `other` is these very tops (a copy of them), not tops made again since
    #[must_use]
    pub fn is_same(&self, other: &Self) -> bool {
        std::sync::Arc::ptr_eq(&self.tops, &other.tops)
    }

    /// The highest ground under `tile` known: its own, else its nearest ancestor's; None without relief there
    #[must_use]
    pub fn top(&self, tile: TileId) -> Option<f64> {
        nearest(&self.tops, tile)
    }

    /// The lowest ground under `tile` known: its own if it was loaded once (the pool may have let go of
    /// it since), else its nearest ancestor's; None if neither ever was
    #[must_use]
    pub fn lowest(&self, tile: TileId) -> Option<f64> {
        nearest(&self.lows, tile)
    }
}

/// The altitude (metres) `altitudes` holds for `tile`, else for its nearest ancestor that has one
fn nearest(altitudes: &HashMap<TileId, f32>, tile: TileId) -> Option<f64> {
    std::iter::successors(Some(tile), |t| t.parent()).find_map(|t| altitudes.get(&t).map(|&h| f64::from(h)))
}

/// The key of tile `z/x/y` in the tree: its level, column and row packed (`MAX_LEVEL` at most)
#[must_use]
pub fn tile_key(z: u8, x: u32, y: u32) -> u64 {
    (u64::from(z) << 58) | (u64::from(x) << 29) | u64::from(y)
}

/// The tile `z/x/y` of a key (`tile_key`)
#[must_use]
pub fn key_tile(key: u64) -> (u8, u32, u32) {
    let mask = (1 << 29) - 1;

    ((key >> 58) as u8, ((key >> 29) & mask) as u32, (key & mask) as u32)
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
    pub fn at_most(self, z: u8) -> Self {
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
}

/// What a view measures every tile with: the copies of the world it draws, its axis, the relief's tops, its reach.
/// Made once per view, for the tiles' streaming traversal (`isard_graphic_engine::streaming`)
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
        let SampledTile {
            apparent,
            distance,
            angle,
        } = sample_tile(self.view, tile, (&self.copies, &self.axis), self.tops)?;
        let far = distance / self.view.center_distance;

        if far > self.reach {
            return None;
        }

        Some(SeenTile {
            apparent,
            size: apparent / far.clamp(1.0, FAR_COARSENING),
            priority: distance * (1.0 + EDGE_DELAY * angle / (isard_graphic_engine::renderer::view::FOV / 2.0)),
        })
    }

    /// Whether a view goes down from `tile` (seen as `seen`), above a source's first level `first` (where the source
    /// has nothing): only if a tile of that level would show at least half of `tile_px`, as `tile` measures it, or at
    /// the view center, where a tile of that level has its size on the plane (large tiles of the globe seen from a
    /// pitched camera have their samples far away, and measure too small). Else the source shows nothing there: a
    /// source starting at level 3 (the relief of the Moon, of Mars) is not asked from afar
    #[must_use]
    pub fn reaches_first_level(&self, tile: TileId, seen: &SeenTile, first: u8, tile_px: f64) -> bool {
        let levels = 2f64.powi(i32::from(first.saturating_sub(tile.z)));

        seen.apparent / levels > tile_px / 2.0
            || (contains(tile, self.view.center) && self.view.world_size / 2f64.powi(i32::from(first)) > tile_px / 2.0)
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
#[must_use]
pub fn contains(tile: TileId, m: DVec2) -> bool {
    let (min, max) = tile.bounds();

    (min.x..max.x).contains(&m.x.rem_euclid(1.0)) && (min.y..max.y).contains(&m.y)
}

/// What the samples of a visible tile say of it (`sample_tile`)
struct SampledTile {
    /// Its size on screen (CSS pixels)
    apparent: f64,
    /// Its distance to the camera (pixels of the local frame)
    distance: f64,
    /// The angle from the view axis of its point nearest to the axis (radians)
    angle: f64,
}

/// A visible tile measured through its samples, on its copy of the world nearest to the center or on another the view
/// draws (`copies`); None if out of view
fn sample_tile(view: &View, tile: TileId, (copies, axis): (&[f64], &Axis), tops: &ReliefTops) -> Option<SampledTile> {
    // Coarse tiles are large and curved: more samples
    let n = if tile.z < 4 { 5 } else { 3 };
    let (min, max) = tile.bounds();

    // A projected plane draws the longitudes near its central meridian only: a conic one wraps round its axis, the
    // others would cover the rest; a transverse one's series holds there
    if let Some(plane) = &view.plane
        && !super::reaches(&plane.plane(), min.x, max.x)
    {
        return None;
    }
    // The samples stand at the altitude of the camera's center (`view.lift`, its ground's: 0 without relief or over
    // the sea), for the size and the distance
    let up = DVec3::new(0.0, 0.0, view.lift);
    let samples = |shift: f64| {
        let mut points = [DVec3::ZERO; MAX_SAMPLES];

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
        .find(|(shift, points)| coarse || samples_in_view(view, tile, *shift, &points[..n * n], (up, tops)))?;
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
    let angle = if axis.ground.is_some_and(|ground| contains(tile, ground)) {
        0.0
    } else {
        points
            .iter()
            .map(|p| (*p - view.eye).normalize().dot(axis.direction).clamp(-1.0, 1.0).acos())
            .fold(f64::INFINITY, f64::min)
    };

    Some(SampledTile {
        apparent: side * (n - 1) as f64 * view.scale_at(distance),
        distance,
        angle,
    })
}

/// Whether the samples of a tile, and on the globe its point nearest to the one under the camera, are in the frustum
/// and in front of the horizon. Over relief, the tile counts as visible if any altitude between its lowest and its
/// highest ground is. The lowest is the sea's level (the center's if lower) until the relief under the tile, or under
/// one of its ancestors, is loaded: from then on, a far tile whose ground all stands above the top of the screen is
/// left out, as `MapLibre`, Cesium and iTowns do. The highest is twice the altitude of the camera's center (a valley
/// with summits round it), or the relief's top if higher. A center at sea level over flat ground, with no sea floor,
/// tests sea level only. On the globe, the samples are tested raised by the sphere's bulge between them too (`bulge`)
fn samples_in_view(view: &View, tile: TileId, shift: f64, points: &[DVec3], (up, tops): (DVec3, &ReliefTops)) -> bool {
    let mut samples = [DVec3::ZERO; MAX_RAISED_SAMPLES];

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
    // The tile's highest and lowest ground, in the local frame (pixels): the summits that rise into view from under
    // the bottom of the screen, the valleys that show past the ground at the center's altitude
    let top = tops.top(tile).map_or(0.0, |h| h * view.vertical);
    let lowest = tops.lowest(tile).map_or(view.lift.min(0.0), |h| h * view.vertical);
    let in_view = if view.lift == 0.0 && top <= 0.0 && lowest >= 0.0 {
        Frustum::reaches_points(&view.view_proj, samples, ALL_PLANES)
    } else {
        let mut column = [DVec3::ZERO; MAX_LIFTED_SAMPLES];
        let highest = (2.0 * view.lift).max(top);

        // The samples stand at the altitude of the camera's center
        for (k, layer) in [lowest - view.lift, highest - view.lift]
            .into_iter()
            .zip(column.chunks_exact_mut(count))
        {
            for (q, p) in layer.iter_mut().zip(samples) {
                *q = *p + DVec3::new(0.0, 0.0, k);
            }
        }

        Frustum::reaches_points(&view.view_proj, &column[..count * 2], ALL_PLANES)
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

/// The tiles of a source's tree as a view sees them: what `streaming` traverses (`streaming::View`)
pub struct StreamedTiles<'a> {
    /// How the view sees each tile
    pub measure: TileMeasure<'a>,
    /// A key of the tree back to its tile, as the source packs it (`camera::tiles::key_tile`)
    pub key_tile: fn(u64) -> (u8, u32, u32),
    /// The size on screen past which the source's tiles are refined (CSS pixels): a tile's error is its size over it
    pub refine_pixels: f64,
    /// The source's first level with content: above it a tile is refined only where that level would show
    /// (`TileMeasure::reaches_first_level`); 0 for the vector tiles, whose traversal goes down every level
    pub first_level: u8,
}

impl streaming::View for StreamedTiles<'_> {
    /// The tile of `node` as the view sees it, the globe's first levels always split; above the source's first level,
    /// split only where that level would show (else selected, with nothing to load)
    fn measure<C>(&self, tree: &SpatialTree<C>, node: u32) -> Option<Measure> {
        let (z, x, y) = (self.key_tile)(tree.key(node));
        let tile = TileId::new(z, x, y);
        let seen = self.measure.measure(tile)?;
        let error = if z < self.first_level {
            if self
                .measure
                .reaches_first_level(tile, &seen, self.first_level, self.refine_pixels)
            {
                f64::INFINITY
            } else {
                0.0
            }
        } else if self.measure.on_globe() && z < GLOBE_MIN_Z {
            f64::INFINITY
        } else {
            seen.size / self.refine_pixels
        };

        Some(Measure {
            error,
            priority: seen.priority,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tile_key_holds_its_level_column_and_row() {
        let deepest = (1u32 << 29) - 1;

        assert_eq!(key_tile(tile_key(18, 132_000, 90_000)), (18, 132_000, 90_000));
        assert_eq!(key_tile(tile_key(29, deepest, deepest)), (29, deepest, deepest));
    }

    #[test]
    fn through_parallel_rays_far_tiles_measure_as_near_ones() {
        let mut camera = super::super::Camera::new(2.35, 48.85, 14.0);

        camera.width = 1200.0;
        camera.height = 800.0;
        camera.pitch = 60.0;

        let mut sizes = |orthographic: bool| {
            camera.orthographic = orthographic;

            let view = camera.view();
            let center = view.center * 16384.0;
            let at = |dy: f64| TileId::new(14, center.x as u32, (center.y + dy) as u32);

            (
                sample_tile(&view, at(1.0), (&[], &Axis::new(&view)), &ReliefTops::default()).map(|tile| tile.apparent),
                sample_tile(&view, at(-1.0), (&[], &Axis::new(&view)), &ReliefTops::default())
                    .map(|tile| tile.apparent),
            )
        };
        let (near, far) = sizes(false);

        assert!(near.unwrap() > 1.2 * far.unwrap());

        let (near, far) = sizes(true);

        assert!((near.unwrap() - far.unwrap()).abs() < 0.1 * near.unwrap());
    }

    #[test]
    fn a_far_tile_is_left_out_once_its_ground_is_known_to_stand_above_the_screen() {
        // The bim example: a plateau at 1,300 m seen from 200 m above it
        let mut camera = super::super::Camera::new(4.2165, 44.8441, 18.2);

        camera.width = 1280.0;
        camera.height = 800.0;
        camera.pitch = 60.0;
        camera.bearing = 180.0;
        camera.elevation = 1300.0;

        let view = camera.view();
        // 5 km away, toward the top of the screen: past the plateau's horizon, not past the sea level's
        let far = super::super::mercator(4.2165, 44.8);
        let parent = TileId::new(12, (far.x * 4096.0) as u32, (far.y * 4096.0) as u32);
        let tile = TileId::new(14, (far.x * 16384.0) as u32, (far.y * 16384.0) as u32);
        let in_view = |lows: &[(TileId, f32)]| {
            let tops = ReliefTops::new(HashMap::from([(parent, 1500.0)])).with_lows(lows.iter().copied().collect());

            TileMeasure::new(&view, &tops, f64::INFINITY).measure(tile).is_some()
        };

        // Not loaded, it may hold a valley
        assert!(in_view(&[]));
        assert!(!in_view(&[(tile, 1200.0)]));
        // Its parent loaded, whose ground is drawn there meanwhile
        assert!(!in_view(&[(parent, 1200.0)]));
        // A valley in it
        assert!(in_view(&[(tile, 300.0)]));
        assert!(in_view(&[(tile, 300.0), (parent, 1200.0)]));
    }

    #[test]
    fn the_frustum_holds_the_center_and_leaves_out_what_is_behind_the_eye() {
        let view = super::super::Camera::new(2.35, 48.85, 14.0).view();
        let frustum = view.frustum();
        let center = DVec3::new(0.0, 0.0, view.lift);
        let behind = view.eye + (view.eye - center) * 2.0;

        assert!(frustum.reaches_sphere(center, 1.0));
        assert!(!frustum.reaches_sphere(behind, 1.0));
        assert!(frustum.reaches_sphere(behind, 4.0 * view.center_distance));
    }
}
