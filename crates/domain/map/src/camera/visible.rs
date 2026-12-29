//! What a layer over the ground reads of the view to find what it draws: the heights it may stand at, how it looks for
//! its squares in view (`look`), the squares of its grid that may show and the ranges of items they hold, kept from
//! frame to frame (`Visible`); and the camera as its anchor reads it (`layer_camera`, the globe's horizon). The grid
//! and its items are the graphic engine's (`isard_graphic_engine::scene::pieces`); this module only reads the view.

use crate::camera::frames::HORIZON_SHARE;
use crate::camera::{Camera, View};
use glam::{DVec2, DVec3};
use isard_geodesy::projection::Projection;
use isard_graphic_engine::renderer::frame::LayerCamera;
use isard_graphic_engine::scene::pieces::{Grid, ranges, ranges_into};
use isard_graphic_engine::scene::world_shift;
use isard_graphic_engine::streaming::{ALL_PLANES, Frustum, NO_FAR_PLANE};

/// Lowest and highest altitudes (pixels of the local frame) a layer may stand at: 0 on flat ground, the range of the
/// body's relief times its exaggeration in relief
#[must_use]
pub fn heights(view: &View, exaggeration: Option<f32>) -> (f64, f64) {
    exaggeration.map_or((0.0, 0.0), |e| {
        let k = view.vertical * f64::from(e);
        let (low, high) = view.body.relief;

        (low * k, high * k)
    })
}

/// How a layer at `origin` looks for its squares in view: the heights it may stand at (`exaggeration`: the relief's,
/// None on flat ground), the copy of the world it is drawn on, `margin` (Mercator) around what its squares hold,
/// squares past the far plane left out
#[must_use]
pub fn look(origin: DVec2, view: &View, exaggeration: Option<f32>, margin: f64) -> Look {
    Look {
        heights: heights(view, exaggeration),
        world_shift: world_shift(origin, view.center),
        margin,
        inside_far_plane: true,
    }
}

/// The camera as the layers read it (`isard_graphic_engine::renderer::frame::LayerCamera`), from `camera` and its
/// `view`
#[must_use]
pub fn layer_camera(camera: &Camera, view: &View) -> LayerCamera {
    LayerCamera {
        center: view.center,
        zoom: camera.zoom,
        bearing: camera.bearing,
        size: (camera.width, camera.height),
        near: view.near,
        horizon: horizon(view),
    }
}

/// The horizon of the globe as the shaders test it: the eye from the sphere's center and `View::faces_camera`'s bound
/// (a point `p` from the center is hidden when `p · eye <= w`); nothing hidden off the globe (w < 0)
#[must_use]
pub fn horizon(view: &View) -> [f32; 4] {
    if view.globe.factor <= 0.0 {
        return [0.0, 0.0, 0.0, -1.0];
    }

    let eye = view.eye - view.sphere_center();
    let r = view.globe.radius;

    [eye.x as f32, eye.y as f32, eye.z as f32, (HORIZON_SHARE * r * r) as f32]
}

/// Ranges of pieces (`first..end`) in the squares of `grid` that may show in `view`, merged when consecutive; `start`:
/// first piece of each square (and the end). `heights`: lowest and highest altitudes the network may stand at
/// (pixels of the local frame); `shift`: whole worlds added to x (the copy of the world nearest to the center).
#[must_use]
pub fn visible(grid: &Grid, start: &[u32], view: &View, heights: (f64, f64), shift: f64) -> Vec<(u32, u32)> {
    ranges(&squares_in_view(grid, view, heights, shift, 0.0, true), start)
}

/// Squares of `grid` that may show in `view`, in increasing order. What a square holds reaches at most half a square
/// plus `margin` (Mercator) out of it; `heights` and `shift` as in `visible`. `far`: squares beyond the far plane are
/// left out (not for what is kept on the far plane rather than clipped, as the shadow volumes of the fills)
#[must_use]
pub fn squares_in_view(grid: &Grid, view: &View, heights: (f64, f64), shift: f64, margin: f64, far: bool) -> Vec<u32> {
    let mut squares = Vec::new();

    let look = Look {
        heights,
        world_shift: shift,
        margin,
        inside_far_plane: far,
    };

    squares_in_view_into(grid, view, look, &mut squares);

    squares
}

/// `squares_in_view` into `out` (cleared first): in view on the layer's copy of the world or on another the view draws
fn squares_in_view_into(grid: &Grid, view: &View, look: Look, out: &mut Vec<u32>) {
    out.clear();

    let reach = 0.5 + look.margin.max(0.0) / grid.size;
    let planes = if look.inside_far_plane {
        ALL_PLANES
    } else {
        NO_FAR_PLANE
    };

    // On its copy of the world, and on those the view draws besides (`View::copies`)
    for copy in std::iter::once(0.0).chain(view.copies()) {
        visit(
            grid,
            view,
            Bounds {
                heights: look.heights,
                world_shift: look.world_shift + copy,
                reach,
                planes,
            },
            (0, 0, grid.cols, grid.rows),
            out,
        );
    }
    out.sort_unstable();
    out.dedup();
}

/// Distance bands `nearest_first_into` orders the squares into
const BANDS: usize = 32;

/// Orders `squares` of `grid` from the nearest the eye to the farthest, by bands of distance (`BANDS`, each in the
/// order it had): a counting sort, as near to front to back as the depth test needs, without a sort's code in the
/// module; `shift`: whole worlds added to x
fn nearest_first_into(grid: &Grid, view: &View, shift: f64, squares: &mut Vec<u32>) {
    let half = DVec2::splat(grid.size / 2.0);
    let distances: Vec<f64> = squares
        .iter()
        .map(|&s| {
            view.position(grid.min + grid.corner(s) + half, shift)
                .distance(view.eye)
        })
        .collect();
    let (near, far) = distances
        .iter()
        .fold((f64::INFINITY, 0.0f64), |(near, far), &d| (near.min(d), far.max(d)));
    let scale = (BANDS - 1) as f64 / (far - near).max(f64::MIN_POSITIVE);
    let band = |d: f64| (((d - near) * scale) as usize).min(BANDS - 1);
    let mut start = [0usize; BANDS + 1];

    for &d in &distances {
        start[band(d) + 1] += 1;
    }
    for b in 0..BANDS {
        start[b + 1] += start[b];
    }

    let mut ordered = vec![0u32; squares.len()];

    for (&s, &d) in squares.iter().zip(&distances) {
        let slot = &mut start[band(d)];

        ordered[*slot] = s;
        *slot += 1;
    }
    *squares = ordered;
}

/// How a layer looks for its squares in view (as `squares_in_view` takes them)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    /// The lowest and highest altitudes it may stand at (pixels of the local frame, `heights`)
    pub heights: (f64, f64),
    /// Whole worlds added to x: the copy of the world it is drawn on
    pub world_shift: f64,
    /// How far what a square holds reaches out of it, past half a square (Mercator)
    pub margin: f64,
    /// Whether the squares past the far plane are left out
    pub inside_far_plane: bool,
}

/// The squares in view of a layer and the ranges of items they hold, kept from frame to frame: their buffers reused,
/// and nothing worked out again for the view they were worked out for (the picking pass after a frame, a frame
/// redrawn for another layer). `invalidate` when the grid or the items change
#[derive(Default)]
pub struct Visible {
    /// What they were worked out for: the view (matrix, center, scale, globe) and the look
    key: Option<ViewKey>,
    squares: Vec<u32>,
    ranges: Vec<(u32, u32)>,
}

/// What the squares in view depend on: the bits of the view's numbers and of the look, and the view's projection (two
/// UTM zones seen from the same camera have the same numbers)
type ViewKey = ([u64; 26], Option<Projection>);

impl Visible {
    /// The bits of everything the squares in view depend on: the view's matrix, center, scale, globe blend and
    /// vertical scale, and the look; and its projection
    fn key(view: &View, look: Look) -> ViewKey {
        let mut key = [0u64; 26];

        for (k, v) in view.view_proj.to_cols_array().into_iter().enumerate() {
            key[k] = v.to_bits();
        }

        let rest = [
            view.center.x,
            view.center.y,
            view.world_size,
            view.globe.factor,
            view.vertical,
            look.heights.0,
            look.heights.1,
            look.world_shift,
            look.margin,
            f64::from(u8::from(look.inside_far_plane)),
        ];

        for (k, v) in rest.into_iter().enumerate() {
            key[16 + k] = v.to_bits();
        }

        (key, view.plane.map(|plane| plane.plane()))
    }

    /// The ranges of items (`start`: the first of each square, and the end) in the squares of `grid` in view, worked
    /// out again only for another view or look
    pub fn update(&mut self, grid: &Grid, start: &[u32], view: &View, look: Look) -> &[(u32, u32)] {
        self.refresh(grid, start, view, look, false)
    }

    /// `update`, the squares nearest the eye first (`nearest_first_into`): solid surfaces drawn front to back, those
    /// behind the first ones hidden by the depth test before they are shaded (the buildings of a tilted city, many
    /// walls deep)
    pub fn update_nearest_first(&mut self, grid: &Grid, start: &[u32], view: &View, look: Look) -> &[(u32, u32)] {
        self.refresh(grid, start, view, look, true)
    }

    fn refresh(&mut self, grid: &Grid, start: &[u32], view: &View, look: Look, nearest_first: bool) -> &[(u32, u32)] {
        let key = Self::key(view, look);

        if self.key != Some(key) {
            squares_in_view_into(grid, view, look, &mut self.squares);
            if nearest_first {
                nearest_first_into(grid, view, look.world_shift, &mut self.squares);
            }
            ranges_into(&self.squares, start, &mut self.ranges);
            self.key = Some(key);
        }

        &self.ranges
    }

    /// The ranges of the last `update` if it was for this view and look (without changing anything: the picking pass)
    #[must_use]
    pub fn cached(&self, view: &View, look: Look) -> Option<&[(u32, u32)]> {
        (self.key == Some(Self::key(view, look))).then_some(self.ranges.as_slice())
    }

    /// The ranges of the last `update`
    #[must_use]
    pub fn ranges(&self) -> &[(u32, u32)] {
        &self.ranges
    }

    /// The squares in view of the last `update`: in increasing order after `update`, the nearest the eye first after
    /// `update_nearest_first`
    #[must_use]
    pub fn squares(&self) -> &[u32] {
        &self.squares
    }

    /// Forgets what was worked out: the grid or the items changed
    pub fn invalidate(&mut self) {
        self.key = None;
    }
}

/// What a square holds and the planes it is tested against
#[derive(Clone, Copy)]
struct Bounds {
    /// The lowest and highest altitudes of what it holds (pixels of the local frame)
    heights: (f64, f64),
    /// Whole worlds added to x
    world_shift: f64,
    /// How far what it holds reaches out of it (in squares)
    reach: f64,
    /// The planes of the frustum tested (`Frustum::cover`)
    planes: u8,
}

/// Quadtree descent over the squares `x0..x1, y0..y1`: blocks out of the frustum are left out whole
fn visit(grid: &Grid, view: &View, bounds: Bounds, block: (u32, u32, u32, u32), out: &mut Vec<u32>) {
    let Bounds {
        heights: (lowest, highest),
        world_shift,
        reach,
        planes,
    } = bounds;
    let (x0, y0, x1, y1) = block;

    if x0 >= x1 || y0 >= y1 {
        return;
    }

    // The block, widened by what its squares hold reaches out of them
    let lo = grid.min + (DVec2::new(f64::from(x0), f64::from(y0)) - reach) * grid.size;
    let hi = grid.min + (DVec2::new(f64::from(x1), f64::from(y1)) + reach) * grid.size;
    let mut corners = [DVec3::ZERO; 18];

    // Three by three points across the block, at the lowest then the highest altitude
    for (k, corner) in corners.iter_mut().enumerate() {
        let (i, j) = (k % 3, (k / 3) % 3);
        let height = if k < 9 { lowest } else { highest };
        let m = lo + (hi - lo) * DVec2::new(i as f64, j as f64) / 2.0;

        let (ground, up) = view.ground_and_up(m, world_shift);

        *corner = ground + up * height;
    }
    let (seen, whole) = Frustum::cover(&view.view_proj, &corners, planes);

    if !seen {
        return;
    }
    // Inside the frustum whole (or a single square): its squares in view, without a projection more (a projected
    // plane's, a polar view's, costs a few logarithms and arctangents a point: a grid in view all over took 150 ms a
    // frame to walk down to each square)
    if whole || (x1 - x0 == 1 && y1 - y0 == 1) {
        out.extend((y0..y1).flat_map(|y| (x0..x1).map(move |x| y * grid.cols + x)));

        return;
    }

    let (mx, my) = (x0 + (x1 - x0).div_ceil(2), y0 + (y1 - y0).div_ceil(2));

    for b in [(x0, y0, mx, my), (mx, y0, x1, my), (x0, my, mx, y1), (mx, my, x1, y1)] {
        visit(grid, view, bounds, b, out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::Camera;
    use isard_geodesy::crs::mercator;
    use isard_graphic_engine::scene::pieces::{Piece, build};

    fn middle(q: &Piece) -> DVec2 {
        DVec2::new(f64::from(q.from[0] + q.to[0]), f64::from(q.from[1] + q.to[1])) / 2.0
    }

    /// A grid of streets south-east of Paris, `n` × `n` nodes 100 m apart
    fn town(n: u32) -> (Vec<DVec2>, Vec<u32>) {
        let o = mercator(2.35, 48.85);
        let step = 100.0 / 40_075_016.686 / 48.85f64.to_radians().cos();
        let nodes = (0..n * n)
            .map(|k| o + DVec2::new(f64::from(k % n), f64::from(k / n)) * step)
            .collect();
        let mut edges = Vec::new();

        for k in 0..n * n {
            if k % n + 1 < n {
                edges.extend([k, k + 1]);
            }

            if k / n + 1 < n {
                edges.extend([k, k + n]);
            }
        }

        (nodes, edges)
    }

    #[test]
    fn a_margin_widens_the_squares_in_view() {
        // Squares of 100 m around a point: a view next to them sees them only with a margin
        let o = mercator(2.35, 48.85);
        let size = 100.0 / 40_075_016.686;
        let grid = Grid::over(o, o + DVec2::splat(size * 4.0), size);
        let mut c = Camera::new(2.35, 48.85, 18.0);

        c.width = 400.0;
        c.height = 400.0;
        c.center = o + DVec2::new(size * 6.5, size * 2.0);

        let view = c.view();

        assert_eq!(
            squares_in_view(&grid, &view, (0.0, 0.0), 0.0, 0.0, true),
            Vec::<u32>::new()
        );

        let wide = squares_in_view(&grid, &view, (0.0, 0.0), 0.0, size * 2.0, true);

        assert!(!wide.is_empty() && wide.is_sorted());
    }

    #[test]
    fn a_grid_in_view_whole_gives_all_its_squares() {
        // 64 × 64 squares of 100 m, seen from above from far enough to hold them all: every one, without going down
        // to each
        let o = mercator(2.35, 48.85);
        let size = 100.0 / 40_075_016.686;
        let grid = Grid::over(o, o + DVec2::splat(size * 63.5), size);
        let mut c = Camera::new(2.35, 48.85, 12.0);

        c.width = 800.0;
        c.height = 800.0;
        c.center = o + DVec2::splat(size * 32.0);

        let all = squares_in_view(&grid, &c.view(), (0.0, 0.0), 0.0, 0.0, true);

        assert_eq!(grid.len(), 64 * 64);
        assert_eq!(all, (0..64 * 64).collect::<Vec<u32>>());

        // Closer and tilted, part of them, at least those a square by square test finds
        c.zoom = 16.0;
        c.pitch = 60.0;

        let view = c.view();
        let some = squares_in_view(&grid, &view, (0.0, 0.0), 0.0, 0.0, true);
        let one_by_one: Vec<u32> = (0..grid.rows)
            .flat_map(|y| (0..grid.cols).map(move |x| (x, y)))
            .filter(|&(x, y)| {
                let mut found = Vec::new();

                visit(
                    &grid,
                    &view,
                    Bounds {
                        heights: (0.0, 0.0),
                        world_shift: 0.0,
                        reach: 0.5,
                        planes: ALL_PLANES,
                    },
                    (x, y, x + 1, y + 1),
                    &mut found,
                );

                !found.is_empty()
            })
            .map(|(x, y)| y * grid.cols + x)
            .collect();

        assert!(!some.is_empty() && some.len() < all.len());
        assert!(one_by_one.iter().all(|s| some.contains(s)), "a square in view left out");
    }

    #[test]
    fn another_projection_under_a_still_camera_has_its_own_squares() {
        // Two UTM zones at the same place: the same numbers in the view, the grid's north turned by some 16°
        let (nodes, edges) = town(200);
        let pieces = build(&nodes, &edges, None, DVec2::ZERO);
        let view = |epsg: u32| {
            let mut camera = Camera::new(2.45, 48.78, 15.0);

            (camera.width, camera.height) = (1200.0, 800.0);
            camera.plane = Projection::from_epsg(epsg);
            camera.view()
        };
        let look = Look {
            heights: (0.0, 0.0),
            world_shift: 0.0,
            margin: 0.0,
            inside_far_plane: true,
        };
        let mut kept = Visible::default();
        let before = kept.update(&pieces.grid, &pieces.start, &view(32631), look).to_vec();
        let after = kept.update(&pieces.grid, &pieces.start, &view(32635), look).to_vec();
        let fresh = Visible::default()
            .update(&pieces.grid, &pieces.start, &view(32635), look)
            .to_vec();

        assert_eq!(after, fresh);
        assert_ne!(after, before);
    }

    #[test]
    fn only_squares_in_view() {
        // 20 km × 20 km of streets, a view of a few hundred metres inside it
        let (nodes, edges) = town(200);
        let p = build(&nodes, &edges, None, DVec2::ZERO);
        let mut c = Camera::new(2.45, 48.78, 16.0);

        c.width = 1200.0;
        c.height = 800.0;

        let view = c.view();
        let ranges = visible(&p.grid, &p.start, &view, (0.0, 0.0), 0.0);
        let drawn: u32 = ranges.iter().map(|(a, b)| b - a).sum();

        assert!(
            drawn > 0 && (drawn as usize) < p.pieces.len() / 50,
            "{drawn} of {}",
            p.pieces.len()
        );

        // Every piece on screen is drawn
        let center = c.center;
        let on_screen = p
            .pieces
            .iter()
            .enumerate()
            .filter(|(_, q)| middle(q).distance(center) * view.world_size < 300.0)
            .map(|(k, _)| k as u32);

        for k in on_screen {
            assert!(ranges.iter().any(|(a, b)| (*a..*b).contains(&k)));
        }
        // Tilted, more squares; far away, none
        c.pitch = 70.0;

        let tilted: u32 = visible(&p.grid, &p.start, &c.view(), (0.0, 0.0), 0.0)
            .iter()
            .map(|(a, b)| b - a)
            .sum();

        assert!(tilted > drawn);

        let mut far = Camera::new(-70.0, 40.0, 14.0);

        far.width = 1200.0;
        far.height = 800.0;
        assert_eq!(visible(&p.grid, &p.start, &far.view(), (0.0, 0.0), 0.0), Vec::new());
    }

    #[test]
    fn visible_squares_are_kept_for_the_same_view() {
        let (nodes, edges) = town(50);
        let p = build(&nodes, &edges, None, DVec2::ZERO);
        let mut c = Camera::new(2.36, 48.84, 16.0);

        c.width = 800.0;
        c.height = 600.0;

        let view = c.view();
        let look = Look {
            heights: (0.0, 0.0),
            world_shift: 0.0,
            margin: 0.0,
            inside_far_plane: true,
        };
        let mut visible = Visible::default();

        assert!(visible.cached(&view, look).is_none());

        let ranges = visible.update(&p.grid, &p.start, &view, look).to_vec();

        assert_eq!(ranges, super::visible(&p.grid, &p.start, &view, (0.0, 0.0), 0.0));
        assert_eq!(visible.cached(&view, look), Some(ranges.as_slice()));
        assert!(visible.squares().is_sorted() && !visible.squares().is_empty());
        // Another view or another look: worked out again
        c.bearing = 30.0;
        assert!(visible.cached(&c.view(), look).is_none());
        let higher = Look {
            heights: (0.0, 1.0),
            ..look
        };

        assert!(visible.cached(&view, higher).is_none());
        visible.invalidate();
        assert!(visible.cached(&view, look).is_none());
    }

    #[test]
    fn the_nearest_squares_first_are_the_same_squares_by_distance() {
        // 64 × 64 squares of 100 m, tilted: the same squares as in order, from the nearest the eye to the farthest
        let o = mercator(2.35, 48.85);
        let size = 100.0 / 40_075_016.686;
        let grid = Grid::over(o, o + DVec2::splat(size * 63.5), size);
        let start: Vec<u32> = (0..=grid.len() as u32).collect();
        let mut c = Camera::new(2.35, 48.85, 16.0);

        (c.width, c.height, c.pitch) = (800.0, 600.0, 60.0);
        c.center = o + DVec2::splat(size * 32.0);

        let view = c.view();
        let look = Look {
            heights: (0.0, 0.0),
            world_shift: 0.0,
            margin: 0.0,
            inside_far_plane: true,
        };
        let mut nearest = Visible::default();

        nearest.update_nearest_first(&grid, &start, &view, look);

        let distance = |s: u32| {
            view.position(grid.min + grid.corner(s) + DVec2::splat(size / 2.0), 0.0)
                .distance(view.eye)
        };
        let mut sorted = nearest.squares().to_vec();

        // By bands: the nearest first and the farthest last, a square never more than a band nearer than the one
        // before
        let d: Vec<f64> = nearest.squares().iter().map(|&s| distance(s)).collect();
        let (near, far) = (
            d.iter().copied().fold(f64::INFINITY, f64::min),
            d.iter().copied().fold(0.0, f64::max),
        );
        let band = (far - near) / (BANDS - 1) as f64;

        assert!(d.windows(2).all(|w| w[1] >= w[0] - band));
        assert!(d[0] - near <= band && far - d[d.len() - 1] <= band);
        sorted.sort_unstable();
        assert_eq!(sorted, squares_in_view(&grid, &view, (0.0, 0.0), 0.0, 0.0, true));
        assert!(sorted.len() > 10);
    }

    #[test]
    fn the_horizon_hides_the_far_side_of_the_globe() {
        // The shader's test in f32, against View::faces_camera
        let behind = |v: &View, p: DVec3| {
            let [x, y, z, w] = horizon(v);
            let q = (p - v.sphere_center()).as_vec3();

            q.dot(glam::Vec3::new(x, y, z)) <= w
        };
        let mut camera = Camera::new(-80.0, 0.0, 1.2);

        camera.globe = true;
        camera.width = 640.0;
        camera.height = 400.0;

        let v = camera.view();

        for lon in (-180..180).step_by(5) {
            for lat in (-80..=80).step_by(10) {
                let m = mercator(f64::from(lon), f64::from(lat));
                let p = v.position(m, -(m.x - v.center.x).round());

                assert_eq!(behind(&v, p), !v.faces_camera(p), "{lon} {lat}");
            }
        }

        // Gale crater, on the far side of Tharsis; Valles Marineris in front
        let at = |lon: f64, lat: f64| {
            let m = mercator(lon, lat);

            v.position(m, -(m.x - v.center.x).round())
        };

        assert!(behind(&v, at(137.44, -4.59)));
        assert!(!behind(&v, at(-59.2, -13.9)));

        // On the plane, nothing hidden
        let mut flat = Camera::new(-80.0, 0.0, 12.0);

        (flat.width, flat.height, flat.pitch) = (800.0, 600.0, 60.0);

        let flat = flat.view();

        assert!(!behind(&flat, flat.position(mercator(-79.0, 0.5), 0.0)));
    }
}
