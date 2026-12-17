//! A model layer's instances cut into blocks of neighbours. The instances are written to the GPU once, block after
//! block (`InstanceBlocks::order`); a view then tests the blocks, not the instances, and its draws read the runs of the
//! buffer its blocks hold (`InstanceBlocks::visible`): a view that moves tests a few hundred boxes for a hundred
//! thousand trees and writes nothing. It is how instanced models are culled elsewhere: a 3D Tiles tile of instances as
//! a whole, a game engine's instances by clusters.

use super::Instance;
use glam::{DVec2, DVec3, DVec4};
use isard_geodesy::crs::mercator;
use isard_graphic_engine::streaming::Frustum;
use isard_map::camera::View;

/// Instances per block. Smaller blocks follow the view's edge closer (fewer instances drawn off screen) but make more
/// boxes to test and more runs to draw. Measured on 100,000 trees seen tilted (`benches/models.rs`, 76,890 of them in
/// view): at 256, 391 boxes tested in some 20 µs, 10 runs, 15 % more instances drawn than in view; at 64, 7 % more
/// but 25 runs and 130 µs; at 1024, 4 runs and 21 % more
pub const BLOCK_INSTANCES: usize = 256;

/// The widest box a view tests, either way (Mercator, the world 1 across). A wider block is always drawn: its corners
/// no longer bound it on the globe, nor when its instances stand on both sides of the antimeridian
const WIDEST_TESTED: f64 = 1.0 / 16.0;

/// Pixels of radius under which an instance is too small to draw: a tree 2 pixels across on the horizon
pub const SMALLEST_PIXELS: f64 = 1.0;

/// The instances of a layer in blocks of `BLOCK_INSTANCES` neighbours, worked out once while the instances and the
/// relief under them stay the same
#[derive(Clone, Debug)]
pub struct InstanceBlocks {
    /// The instances' indices as the buffer holds them: block after block (one that is not a number left out)
    order: Vec<u32>,
    blocks: Vec<Block>,
    origin: DVec2,
    footprint: (DVec2, DVec2),
}

/// A block: where its instances are in the order, and what bounds them
#[derive(Clone, Copy, Debug)]
struct Block {
    /// Its instances: `order[first..end]`
    first: u32,
    end: u32,
    /// The box of their feet (Mercator)
    min: DVec2,
    max: DVec2,
    /// Their lowest and highest altitudes (metres, the relief under them included)
    low: f64,
    high: f64,
    /// The largest of their spheres' radii (metres)
    radius: f64,
    /// The largest of their latitudes' secants (one over the cosine: the plane's scale there)
    secant: f64,
}

/// An instance's sphere: its index among the instances, its foot (Mercator) and altitude (metres), its radius (metres)
/// and its latitude's secant
struct Sphere {
    index: u32,
    foot: DVec2,
    altitude: f64,
    radius: f64,
    secant: f64,
}

/// No instance: the center of the world
impl Default for InstanceBlocks {
    fn default() -> Self {
        Self {
            order: Vec::new(),
            blocks: Vec::new(),
            origin: DVec2::splat(0.5),
            footprint: (DVec2::splat(0.5), DVec2::splat(0.5)),
        }
    }
}

impl InstanceBlocks {
    /// The blocks of `instances` (one that is not a number left out): each one's sphere `reach` metres (a model's, at
    /// scale 1) times its scale round its foot at `altitude(i)` metres, on a body of `circumference` metres
    #[must_use]
    pub fn new(instances: &[Instance], altitude: &dyn Fn(usize) -> f64, reach: f64, circumference: f64) -> Self {
        let spheres: Vec<Sphere> = instances
            .iter()
            .enumerate()
            .filter(|(_, instance)| instance.valid())
            .map(|(i, instance)| Sphere {
                index: i as u32,
                foot: mercator(instance.lon, instance.lat),
                altitude: altitude(i),
                radius: reach * instance.scale.abs(),
                secant: 1.0 / instance.lat.to_radians().cos().max(1e-6),
            })
            .collect();

        if spheres.is_empty() {
            return Self::default();
        }

        let none = (DVec2::splat(f64::INFINITY), DVec2::splat(f64::NEG_INFINITY));
        let (min, max) = spheres
            .iter()
            .fold(none, |(min, max), s| (min.min(s.foot), max.max(s.foot)));
        let footprint = spheres.iter().fold(none, |(min, max), s| {
            let r = s.radius * s.secant / circumference;

            (min.min(s.foot - r), max.max(s.foot + r))
        });
        // Neighbours on the ground next to each other in the order: along the Z curve of a grid over their feet
        let cell = (max - min).max(DVec2::splat(f64::MIN_POSITIVE)) / f64::from(u16::MAX);
        let mut along: Vec<(u32, &Sphere)> = spheres
            .iter()
            .map(|s| {
                let at = ((s.foot - min) / cell).as_uvec2();

                (spread(at.x) | spread(at.y) << 1, s)
            })
            .collect();

        along.sort_unstable_by_key(|&(z, s)| (z, s.index));

        let blocks = along
            .chunks(BLOCK_INSTANCES)
            .enumerate()
            .map(|(k, block)| Block::of(block.iter().map(|&(_, s)| s), (k * BLOCK_INSTANCES) as u32))
            .collect();

        Self {
            order: along.iter().map(|(_, s)| s.index).collect(),
            blocks,
            origin: (min + max) / 2.0,
            footprint,
        }
    }

    /// The instances' indices as the buffer holds them, block after block
    #[must_use]
    pub fn order(&self) -> &[u32] {
        &self.order
    }

    /// The middle of the instances (Mercator; the center of the world without any): the layer's origin, their offsets
    /// small from it in f32
    #[must_use]
    pub const fn origin(&self) -> DVec2 {
        self.origin
    }

    /// The instances' footprint (Mercator, its corners), their reach included; the center of the world without any
    #[must_use]
    pub const fn footprint(&self) -> (DVec2, DVec2) {
        self.footprint
    }

    /// The instances one of `views` can show, as runs of the order (first, end): the blocks whose sphere is not wholly
    /// beyond one of a view's planes, nor all of instances smaller than `SMALLEST_PIXELS` in its target (each view
    /// with the pixels from its target's middle to its top). The others are left out of its draws: a camera's off
    /// screen or lost in the distance, a sun's out of its shadow map or under one of its texels
    #[must_use]
    pub fn visible(&self, views: &[(&View, f64)]) -> Vec<(u32, u32)> {
        let tests: Vec<ViewTest> = views.iter().map(|&(view, half)| ViewTest::new(view, half)).collect();
        let mut runs: Vec<(u32, u32)> = Vec::new();

        for block in &self.blocks {
            if !tests.iter().any(|test| test.shows(block)) {
                continue;
            }

            match runs.last_mut() {
                Some(run) if run.1 == block.first => run.1 = block.end,
                _ => runs.push((block.first, block.end)),
            }
        }

        runs
    }
}

impl Block {
    /// The block of `spheres`, the first of them at `first` in the order
    fn of<'a>(spheres: impl Iterator<Item = &'a Sphere>, first: u32) -> Self {
        let empty = Self {
            first,
            end: first,
            min: DVec2::splat(f64::INFINITY),
            max: DVec2::splat(f64::NEG_INFINITY),
            low: f64::INFINITY,
            high: f64::NEG_INFINITY,
            radius: 0.0,
            secant: 0.0,
        };

        spheres.fold(empty, |block, s| Self {
            first,
            end: block.end + 1,
            min: block.min.min(s.foot),
            max: block.max.max(s.foot),
            low: block.low.min(s.altitude),
            high: block.high.max(s.altitude),
            radius: block.radius.max(s.radius),
            secant: block.secant.max(s.secant),
        })
    }
}

/// A view as the blocks are tested against it
struct ViewTest<'a> {
    view: &'a View,
    frustum: Frustum,
    /// Pixels in the target, at distance 1, of a unit of the local frame: the projection's focal length (a
    /// perspective's over the distance, `w`)
    focal: f64,
    /// The row of the view's matrix giving that distance
    w_row: DVec4,
}

impl<'a> ViewTest<'a> {
    /// `view`, its target `half_height` pixels from its middle to its top
    fn new(view: &'a View, half_height: f64) -> Self {
        let m = view.view_proj;

        Self {
            view,
            frustum: view.frustum(),
            focal: DVec3::new(m.x_axis.y, m.y_axis.y, m.z_axis.y).length() * half_height,
            w_row: m.row(3),
        }
    }

    /// Whether the view can show some instance of `block`
    fn shows(&self, block: &Block) -> bool {
        if (block.max - block.min).max_element() > WIDEST_TESTED {
            return true;
        }

        let view = self.view;
        let center = view.surface(
            (block.min + block.max) / 2.0,
            f64::midpoint(block.low, block.high) * view.vertical,
        );
        // The block's sphere in the view's local frame: as far as the farthest corner of its box, low or high
        let corners = [
            block.min,
            DVec2::new(block.max.x, block.min.y),
            block.max,
            DVec2::new(block.min.x, block.max.y),
        ];
        let across = corners
            .iter()
            .flat_map(|&corner| [block.low, block.high].map(|h| view.surface(corner, h * view.vertical)))
            .map(|corner| corner.distance(center))
            .fold(0.0, f64::max);
        // Its largest instance: pixels a metre across (the plane's scale there) and up, the larger
        let largest = block.radius * view.pixels_per_metre_secant(block.secant).max(view.vertical);
        // The distance of its nearest point
        let w = self.w_row.dot(center.extend(1.0)).abs() - self.w_row.truncate().length() * across;

        largest * self.focal / w.max(f64::MIN_POSITIVE) >= SMALLEST_PIXELS
            && self.frustum.reaches_sphere(center, across + largest)
    }
}

/// The 16 low bits of `v` spread to the even bits: two of them interleaved number a grid's cells along its Z curve
const fn spread(v: u32) -> u32 {
    let v = (v | v << 8) & 0x00ff_00ff;
    let v = (v | v << 4) & 0x0f0f_0f0f;
    let v = (v | v << 2) & 0x3333_3333;

    (v | v << 1) & 0x5555_5555
}

#[cfg(test)]
mod tests {
    use super::*;

    fn standing(lon: f64, lat: f64) -> Instance {
        Instance {
            lon,
            lat,
            altitude: 0.0,
            heading: 0.0,
            pitch: 0.0,
            roll: 0.0,
            scale: 1.0,
        }
    }

    fn camera_view(lon: f64, lat: f64, zoom: f64) -> View {
        let mut camera = isard_map::camera::Camera::new(lon, lat, zoom);

        camera.width = 800.0;
        camera.height = 600.0;
        camera.pitch = 50.0;

        camera.view()
    }

    /// The instances `view` draws (their indices, sorted), their model reaching `reach` metres
    fn drawn(instances: &[Instance], reach: f64, view: &View) -> Vec<u32> {
        let blocks = InstanceBlocks::new(instances, &|_| 0.0, reach, 40_075_016.685_578_5);
        let mut drawn: Vec<u32> = blocks
            .visible(&[(view, 300.0)])
            .iter()
            .flat_map(|&(first, end)| blocks.order()[first as usize..end as usize].iter().copied())
            .collect();

        drawn.sort_unstable();
        drawn
    }

    /// 16,384 trees on a grid some 15 m apart, 2 km across, around `(lon, lat)`
    fn grove(lon: f64, lat: f64) -> Vec<Instance> {
        (0..16_384)
            .map(|i| {
                standing(
                    lon + f64::from(i % 128 - 64) * 2e-4,
                    lat + f64::from(i / 128 - 64) * 1.4e-4,
                )
            })
            .collect()
    }

    #[test]
    fn every_instance_is_in_the_order_once_but_one_that_is_not_a_number() {
        let mut instances = grove(2.424_573, 48.845_726);

        instances[7].lon = f64::NAN;

        let blocks = InstanceBlocks::new(&instances, &|_| 0.0, 10.0, 40_075_016.685_578_5);
        let mut order = blocks.order().to_vec();

        order.sort_unstable();
        assert_eq!(order, (0..16_384).filter(|&i| i != 7).collect::<Vec<u32>>());
    }

    #[test]
    fn a_block_holds_neighbours() {
        let instances = grove(2.424_573, 48.845_726);
        let blocks = InstanceBlocks::new(&instances, &|_| 0.0, 10.0, 40_075_016.685_578_5);

        // 16,384 trees on a square grid: 64 blocks, each a sixty-fourth of the grove (an eighth of its side)
        assert_eq!(blocks.blocks.len(), 64);
        for block in &blocks.blocks {
            let side = (block.max - block.min) / (blocks.footprint.1 - blocks.footprint.0);

            assert!(side.max_element() < 0.13, "a block {side} of the grove");
        }
    }

    #[test]
    fn the_blocks_off_screen_are_left_out_and_every_instance_in_view_is_drawn() {
        // The view some 150 m across at zoom 18, in the middle of a grove 2 km across
        let instances = grove(2.424_573, 48.845_726);
        let view = camera_view(2.424_573, 48.845_726, 18.0);
        let drawn = drawn(&instances, 10.0, &view);
        let frustum = view.frustum();
        let in_view = |instance: &Instance| {
            let at = view.surface(mercator(instance.lon, instance.lat), 0.0);

            frustum.reaches_sphere(at, 10.0 * view.pixels_per_metre(instance.lat))
        };

        let seen = instances.iter().filter(|instance| in_view(instance)).count();

        assert!(
            drawn.len() < instances.len() / 4,
            "{} drawn, {seen} in view",
            drawn.len()
        );
        assert!(
            instances
                .iter()
                .enumerate()
                .all(|(i, instance)| !in_view(instance) || drawn.binary_search(&(i as u32)).is_ok())
        );
    }

    #[test]
    fn blocks_next_to_each_other_in_the_order_make_one_run() {
        let instances = grove(2.424_573, 48.845_726);
        let blocks = InstanceBlocks::new(&instances, &|_| 0.0, 10.0, 40_075_016.685_578_5);
        // From far enough above to see the whole grove, its trees a few pixels high
        let view = camera_view(2.424_573, 48.845_726, 13.0);

        assert_eq!(blocks.visible(&[(&view, 300.0)]), vec![(0, 16_384)]);
    }

    #[test]
    fn a_model_reaching_into_the_view_is_kept() {
        let view = camera_view(2.424_573, 48.845_726, 17.0);
        // 600 m east of the center: out with a 10 m model, in with a 1 km one (or a 10 m one scaled 100 times)
        let east = standing(2.4328, 48.845_726);

        assert_eq!(drawn(&[east], 10.0, &view), Vec::<u32>::new());
        assert_eq!(drawn(&[east], 1000.0, &view), vec![0]);
        assert_eq!(drawn(&[Instance { scale: 100.0, ..east }], 10.0, &view), vec![0]);
    }

    #[test]
    fn a_model_lost_in_the_distance_is_left_out() {
        // At the center, zoomed out to 9 (some 300 m a pixel): a 10 m tree under a pixel, a 1 km one kept
        let view = camera_view(2.424_573, 48.845_726, 9.0);
        let tree = standing(2.424_573, 48.845_726);

        assert_eq!(drawn(&[tree], 10.0, &view), Vec::<u32>::new());
        assert_eq!(drawn(&[tree], 1000.0, &view), vec![0]);
        // Close by, at zoom 17, the 10 m tree is kept
        let near = camera_view(2.424_573, 48.845_726, 17.0);

        assert_eq!(drawn(&[tree], 10.0, &near), vec![0]);
    }

    #[test]
    fn instances_spread_over_the_world_are_always_drawn() {
        // Three planes a continent apart, none near the view: one block too wide to test
        let planes = [standing(2.4, 48.8), standing(-74.0, 40.7), standing(139.7, 35.7)];
        let view = camera_view(-150.0, -30.0, 17.0);

        assert_eq!(drawn(&planes, 30.0, &view), vec![0, 1, 2]);
    }

    #[test]
    fn a_block_one_of_two_views_shows_is_drawn() {
        let tree = [standing(2.424_573, 48.845_726)];
        let blocks = InstanceBlocks::new(&tree, &|_| 0.0, 10.0, 40_075_016.685_578_5);
        let (here, elsewhere) = (
            camera_view(2.424_573, 48.845_726, 17.0),
            camera_view(2.5, 48.845_726, 17.0),
        );

        assert_eq!(blocks.visible(&[(&elsewhere, 300.0)]), vec![]);
        assert_eq!(blocks.visible(&[(&elsewhere, 300.0), (&here, 300.0)]), vec![(0, 1)]);
    }
}
