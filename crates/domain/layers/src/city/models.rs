//! A model layer: a glTF model drawn at many positions. Where and how each instance stands, as the page gives them
//! (standing, or moving along a path at the map's time, `paths`), the clip of its animations played, its glow at night
//! and the feature highlighted (`ModelLayer`); the instances as the vertex shader reads them (their offsets from the
//! layer's origin, their model matrices: `instance_data`), and those a view can show (`visible`). Its mesh and the GPU
//! buffers it is drawn from are the graphic engine's (`isard_graphic_engine::renderer::models`), held beside it.

#[cfg(isard_api)]
pub mod api;
pub mod file;
pub mod paths;

use glam::{DMat3, DMat4, DVec2, DVec3};
use isard_geodesy::crs::mercator;
use isard_graphic_engine::renderer::models::{INSTANCE_FLOATS, InstancePlace, pack_instance};
use isard_map::camera::View;
use paths::Path;

/// Numbers per instance handed over by the page: longitude, latitude, altitude, heading, pitch, roll, scale
pub const INSTANCE_NUMBERS: usize = 7;

/// Where and how an instance stands
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Instance {
    /// Degrees
    pub lon: f64,
    /// Degrees
    pub lat: f64,
    /// Metres, above the ground or above the ellipsoid (`ModelLayer::ground`)
    pub altitude: f64,
    /// Degrees, clockwise from the north
    pub heading: f64,
    /// Degrees, nose up
    pub pitch: f64,
    /// Degrees, right side down
    pub roll: f64,
    /// Size factor of the model (1: its own size, its units read as metres)
    pub scale: f64,
}

impl Instance {
    /// Its numbers as the page gives them (`parse`): longitude, latitude, altitude, heading, pitch, roll, scale
    #[must_use]
    pub fn numbers(&self) -> [f64; INSTANCE_NUMBERS] {
        [
            self.lon,
            self.lat,
            self.altitude,
            self.heading,
            self.pitch,
            self.roll,
            self.scale,
        ]
    }

    /// The instances of the page's numbers (`INSTANCE_NUMBERS` each); one that is not a number is left out
    #[must_use]
    pub fn parse(numbers: &[f64]) -> Vec<Self> {
        numbers
            .as_chunks::<INSTANCE_NUMBERS>()
            .0
            .iter()
            .map(|&[lon, lat, altitude, heading, pitch, roll, scale]| Self {
                lon,
                lat,
                altitude,
                heading,
                pitch,
                roll,
                scale,
            })
            .collect()
    }

    fn valid(&self) -> bool {
        [
            self.lon,
            self.lat,
            self.altitude,
            self.heading,
            self.pitch,
            self.roll,
            self.scale,
        ]
        .iter()
        .all(|v| v.is_finite())
            && self.lat.abs() <= 90.0
    }

    /// Model coordinates (the decoded mesh: glTF's y up turned to z up, around `anchor`) to the instance's east-north-up
    /// frame in metres: the model's front (glTF +Z) to the north turned by the heading, its up (glTF +Y) to the
    /// vertical, then pitch, roll and scale
    #[must_use]
    pub fn matrix(&self, anchor: DVec3) -> DMat4 {
        let turn = DMat3::from_rotation_z(-self.heading.to_radians())
            * DMat3::from_rotation_x(self.pitch.to_radians())
            * DMat3::from_rotation_y(self.roll.to_radians())
            * self.scale;
        // The decoder turns glTF's front (+Z) to the south: half a turn about the vertical faces it north
        let linear = DMat3::from_cols(-turn.x_axis, -turn.y_axis, turn.z_axis);

        // In three by three matrices, the anchor's move last: written for a hundred thousand trees at once
        DMat4::from_mat3_translation(linear, linear * anchor)
    }
}

/// The instances' footprint (Mercator, its corners): `reach` metres (a model's, at scale 1) times each one's scale
/// around it, on a body of `circumference` metres; the center of the world without any
#[must_use]
pub fn footprint(instances: &[Instance], reach: f64, circumference: f64) -> (DVec2, DVec2) {
    InstanceSpheres::new(instances, &|_| 0.0, reach).footprint(circumference)
}

/// The middle of the instances (Mercator; the center of the world without any): the layer's origin, their offsets
/// small from it in f32
#[must_use]
pub fn origin_of(instances: &[Instance]) -> DVec2 {
    InstanceSpheres::new(instances, &|_| 0.0, 0.0).origin()
}

/// The instances as the vertex shader reads them (`INSTANCE_FLOATS` floats each, packed by the graphic engine), from
/// `origin`; `anchor` the mesh's, `ground` the altitude of the relief under instance `i` (metres, as drawn). One left
/// out (not a number) all zeros: it keeps its index, which the picking gives back
#[must_use]
pub fn instance_data(
    instances: &[Instance],
    anchor: DVec3,
    origin: DVec2,
    ground: impl Fn(usize) -> Option<f64>,
) -> Vec<f32> {
    let mut out = Vec::with_capacity(instances.len() * INSTANCE_FLOATS);

    for (i, instance) in instances.iter().enumerate() {
        let place = instance.valid().then(|| InstancePlace {
            offset: mercator(instance.lon, instance.lat) - origin,
            altitude: instance.altitude + ground(i).unwrap_or(0.0),
            matrix: instance.matrix(anchor),
            lat: instance.lat.to_radians(),
            lon: instance.lon.to_radians(),
        });

        pack_instance(&mut out, place.as_ref());
    }

    out
}

/// Pixels of radius under which an instance is too small to draw (`visible`): a tree 2 pixels across on the horizon
pub const SMALLEST_PIXELS: f64 = 1.0;

/// The instances `view` can show (their indices, in order): those whose sphere, `reach` metres (a model's, at scale 1)
/// times their scale round their foot at `altitude(i)` (metres, the relief under it included), is not wholly beyond one
/// of the view's planes, nor smaller than `SMALLEST_PIXELS` in its target, `half_height` pixels from its middle to its
/// top. The others are left out of its draws: a camera's off screen or lost in the distance, a sun's out of its shadow
/// map or under one of its texels. A layer testing the same instances at every frame keeps their `InstanceSpheres`
#[must_use]
pub fn visible(
    instances: &[Instance],
    altitude: &dyn Fn(usize) -> f64,
    reach: f64,
    (view, half_height): (&View, f64),
) -> Vec<u32> {
    InstanceSpheres::new(instances, altitude, reach).visible((view, half_height))
}

/// The instances' spheres as `visible` tests them, worked out once while the instances and the relief under them stay
/// the same: a view's test then needs no trigonometry (a drag tests a hundred thousand trees at every frame; their
/// Mercator positions and latitudes' cosines computed again each time held the main thread for most of a frame)
#[derive(Clone, Debug, Default)]
pub struct InstanceSpheres {
    spheres: Vec<InstanceSphere>,
}

/// An instance's sphere: its index among the instances, its foot (Mercator) and altitude (metres, the relief under it
/// included), its radius (metres), and its latitude's secant (one over its cosine: the plane's scale there)
#[derive(Clone, Copy, Debug)]
struct InstanceSphere {
    index: u32,
    foot: DVec2,
    altitude: f64,
    radius: f64,
    secant: f64,
}

impl InstanceSpheres {
    /// The spheres of `instances` (one that is not a number left out), `reach` metres (a model's, at scale 1) times
    /// their scale round their foot at `altitude(i)` metres
    #[must_use]
    pub fn new(instances: &[Instance], altitude: &dyn Fn(usize) -> f64, reach: f64) -> Self {
        let spheres = instances
            .iter()
            .enumerate()
            .filter(|(_, instance)| instance.valid())
            .map(|(i, instance)| InstanceSphere {
                index: i as u32,
                foot: mercator(instance.lon, instance.lat),
                altitude: altitude(i),
                radius: reach * instance.scale.abs(),
                secant: 1.0 / instance.lat.to_radians().cos().max(1e-6),
            })
            .collect();

        Self { spheres }
    }

    /// The middle of the instances (`origin_of`)
    #[must_use]
    pub fn origin(&self) -> DVec2 {
        let (min, max) = self.spheres.iter().fold(
            (DVec2::splat(f64::INFINITY), DVec2::splat(f64::NEG_INFINITY)),
            |(min, max), s| (min.min(s.foot), max.max(s.foot)),
        );

        if min.x <= max.x {
            (min + max) / 2.0
        } else {
            DVec2::splat(0.5)
        }
    }

    /// The instances' footprint on a body of `circumference` metres (`footprint`)
    #[must_use]
    pub fn footprint(&self, circumference: f64) -> (DVec2, DVec2) {
        let (min, max) = self.spheres.iter().fold(
            (DVec2::splat(f64::INFINITY), DVec2::splat(f64::NEG_INFINITY)),
            |(min, max), s| {
                let r = s.radius * s.secant / circumference;

                (min.min(s.foot - r), max.max(s.foot + r))
            },
        );

        if min.x <= max.x {
            (min, max)
        } else {
            (DVec2::splat(0.5), DVec2::splat(0.5))
        }
    }

    /// The instances `view` can show (`visible`), their indices in order
    #[must_use]
    pub fn visible(&self, (view, half_height): (&View, f64)) -> Vec<u32> {
        let frustum = view.frustum();
        // Clip units per unit of the local frame, up the target: the projection's focal length (a perspective's over
        // the distance, `w`)
        let m = view.view_proj;
        let focal = DVec3::new(m.x_axis.y, m.y_axis.y, m.z_axis.y).length() * half_height;
        let w_row = m.row(3);

        self.spheres
            .iter()
            .filter(|s| {
                let at = view.surface(s.foot, s.altitude * view.vertical);
                // Pixels a metre across (the plane's scale there) and up, the larger
                let across = view.pixels_per_metre_secant(s.secant);
                let radius = s.radius * across.max(view.vertical);
                let w = w_row.dot(at.extend(1.0)).abs().max(f64::MIN_POSITIVE);

                radius * focal / w >= SMALLEST_PIXELS && frustum.reaches_sphere(at, radius)
            })
            .map(|s| s.index)
            .collect()
    }
}

/// The farthest a model's vertices reach from its foot, metres at scale 1 (positions about `anchor`): its instances'
/// footprint and their spheres in view
#[must_use]
pub fn reach(anchor: DVec3, positions: impl Iterator<Item = [f32; 3]>) -> f64 {
    positions
        .map(|[x, y, z]| (anchor + DVec3::new(f64::from(x), f64::from(y), f64::from(z))).length())
        .filter(|d| d.is_finite())
        .fold(0.0, f64::max)
}

/// The glow at night: the part of the model it lights, metres from its foot up (a street lamp's head), and its light
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glow {
    /// Metres from the model's foot up
    pub from: f32,
    /// Linear red, green, blue
    pub color: [f32; 3],
}

/// A feature of the model highlighted (an IFC model's element) and its color
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Highlight {
    /// The feature's number in the model (`hit.index` of a pick)
    pub feature: f32,
    /// Linear red, green, blue
    pub color: [f32; 3],
}

/// A clip of the model's animations played: its name (empty: the first), its speed, and the time it follows
#[derive(Clone, Debug, PartialEq)]
pub struct Animation {
    /// Its name in the file; empty: the first
    pub clip: String,
    /// Seconds of the clip a second (0 holds it)
    pub speed: f64,
    /// At the map's time (`ModelLayer::place_at`), played and stopped with its clock, rather than the frames' time
    pub clock: bool,
    /// On the frames' time, when it started (ms, the frames' clock): the page keeps it, so that a layer made again (the
    /// GPU lost and given back) plays on where it was
    pub since: f64,
}

/// An instance moving along a path: its index, its path, and its own heading added to the path's bearing (a model
/// whose front is not glTF's +Z)
#[derive(Clone, Debug, PartialEq)]
struct Moving {
    /// Its index in the instances
    instance: usize,
    /// Its points at their times
    path: Path,
    /// Degrees
    heading: f64,
}

/// A model layer without its mesh: its instances and how they are drawn
#[derive(Debug, Default)]
pub struct ModelLayer {
    instances: Vec<Instance>,
    /// Altitudes above the relief (else above the ellipsoid)
    ground: bool,
    moving: Vec<Moving>,
    /// Bumped when the instances move or change: their floats written again
    version: u64,
    /// None: no glow
    pub glow: Option<Glow>,
    /// None: nothing highlighted
    pub highlight: Option<Highlight>,
    /// None: the model at rest
    animation: Option<Animation>,
    /// The frame's time (ms) a clip on the frames' time was last stepped to (`advance`)
    now: f64,
    /// The map's time (ms) last given (`place_at`): where a clip following the clock is
    time: f64,
    /// An IFC model's storey of each of its primitives (`ifc::mesh`); empty for another model
    primitive_storeys: Vec<u32>,
    /// The storeys shown, from the lowest up to this one; None: all
    storeys_up_to: Option<u32>,
}

impl ModelLayer {
    /// A layer of `instances`, their altitudes above the relief if `ground`
    #[must_use]
    pub fn new(instances: Vec<Instance>, ground: bool) -> Self {
        Self {
            instances,
            ground,
            ..Self::default()
        }
    }

    /// Where the model stands, the instances on paths where the last time placed them
    #[must_use]
    pub fn instances(&self) -> &[Instance] {
        &self.instances
    }

    /// Whether the altitudes are above the relief
    #[must_use]
    pub const fn ground(&self) -> bool {
        self.ground
    }

    /// Changes each time the instances move or are replaced
    #[must_use]
    pub const fn version(&self) -> u64 {
        self.version
    }

    /// The instances placed anew, none on a path
    pub fn set_instances(&mut self, instances: Vec<Instance>) {
        self.instances = instances;
        self.moving.clear();
        self.version += 1;
    }

    /// The instances moving along paths, placed at the map's time last given: `indices` the instance of each path, its
    /// heading its own (`Instance::heading`)
    pub fn set_paths(&mut self, indices: &[u32], paths: Vec<Path>) {
        self.moving = indices
            .iter()
            .zip(paths)
            .map(|(&i, path)| Moving {
                instance: i as usize,
                path,
                heading: self.instances.get(i as usize).map_or(0.0, |instance| instance.heading),
            })
            .collect();
        self.place_at(self.time);
    }

    /// The model's next `count` primitives are of storey `storey` of an IFC model (one storey's primitives arriving
    /// after those below it, `ifc::mesh`)
    pub fn add_primitive_storeys(&mut self, storey: u32, count: usize) {
        self.primitive_storeys.extend(std::iter::repeat_n(storey, count));
    }

    /// The storeys shown, from the lowest up to `up_to`; None: all. A primitive of a storey above is not drawn
    pub const fn set_storeys_up_to(&mut self, up_to: Option<u32>) {
        self.storeys_up_to = up_to;
    }

    /// Whether primitive `k` of the model is drawn: always, but for an IFC model's storey above those shown
    #[must_use]
    pub fn shows_primitive(&self, k: usize) -> bool {
        match (self.storeys_up_to, self.primitive_storeys.get(k)) {
            (Some(up_to), Some(&storey)) => storey <= up_to,
            _ => true,
        }
    }

    /// The clip played; none: the model at rest
    pub fn set_animation(&mut self, animation: Option<Animation>) {
        self.animation = animation;
    }

    /// The clip played
    #[must_use]
    pub const fn animation(&self) -> Option<&Animation> {
        self.animation.as_ref()
    }

    /// A clip on the frames' time stepped to the frame's time `now` (ms); whether it plays on, and so asks for another
    /// frame
    pub fn advance(&mut self, now: f64) -> bool {
        self.now = now;

        self.animation.as_ref().is_some_and(|a| !a.clock && a.speed != 0.0)
    }

    /// The clip to pose the model at and how far into it (seconds): the map's time for a clip following the clock,
    /// else the frames' since it started; none at rest
    #[must_use]
    pub fn pose(&self) -> Option<(&str, f64)> {
        self.animation.as_ref().map(|a| {
            let ms = if a.clock {
                self.time
            } else {
                (self.now - a.since).max(0.0)
            };

            (a.clip.as_str(), ms / 1000.0 * a.speed)
        })
    }

    /// The instances on paths placed where they stand at the map's time `time` (ms), a clip following the clock
    /// moved there; whether something moved
    pub fn place_at(&mut self, time: f64) -> bool {
        // The same time given again (each frame of a paused clock) moves nothing
        let clocked = self.animation.as_ref().is_some_and(|a| a.clock) && time.to_bits() != self.time.to_bits();
        let mut moved = clocked;

        self.time = time;

        for moving in &self.moving {
            let (Some(place), Some(instance)) = (moving.path.at(time), self.instances.get_mut(moving.instance)) else {
                continue;
            };
            let next = Instance {
                lon: place.lon,
                lat: place.lat,
                altitude: place.altitude,
                heading: place.heading + moving.heading,
                ..*instance
            };

            moved |= next != *instance;
            *instance = next;
        }
        if moved {
            self.version += 1;
        }

        moved
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn instance(heading: f64, pitch: f64, roll: f64, scale: f64) -> Instance {
        Instance {
            lon: 2.424_573,
            lat: 48.845_726,
            altitude: 0.0,
            heading,
            pitch,
            roll,
            scale,
        }
    }

    /// glTF axes as the decoder leaves them (y up turned to z up: +Z front to -y, +Y up to +z, +X left stays +x)
    const FRONT: DVec3 = DVec3::NEG_Y;
    const UP: DVec3 = DVec3::Z;
    const LEFT: DVec3 = DVec3::X;

    fn close(a: DVec3, b: DVec3) -> bool {
        (a - b).length() < 1e-9
    }

    #[test]
    fn the_front_faces_the_heading() {
        // Heading 0: front north, up up, left west; 90: front east, left north
        let m = instance(0.0, 0.0, 0.0, 1.0).matrix(DVec3::ZERO);

        assert!(close(m.transform_vector3(FRONT), DVec3::Y));
        assert!(close(m.transform_vector3(UP), DVec3::Z));
        assert!(close(m.transform_vector3(LEFT), DVec3::NEG_X));

        let m = instance(90.0, 0.0, 0.0, 1.0).matrix(DVec3::ZERO);

        assert!(close(m.transform_vector3(FRONT), DVec3::X));
        assert!(close(m.transform_vector3(LEFT), DVec3::Y));

        // Pitch 90 points the nose up; roll 90 lays the right side down (up to the east when facing north)
        let m = instance(0.0, 90.0, 0.0, 1.0).matrix(DVec3::ZERO);

        assert!(close(m.transform_vector3(FRONT), DVec3::Z));

        let m = instance(0.0, 0.0, 90.0, 1.0).matrix(DVec3::ZERO);

        assert!(close(m.transform_vector3(UP), DVec3::X));
    }

    #[test]
    fn the_footprint_spans_the_instances_and_their_reach() {
        // At the equator on a body of 1000 m, 10 m at scale 2 is 0.02 of the world each side
        let at = |lon: f64, scale: f64| Instance {
            lat: 0.0,
            lon,
            ..instance(0.0, 0.0, 0.0, scale)
        };
        let (min, max) = footprint(&[at(0.0, 2.0), at(90.0, 1.0)], 10.0, 1000.0);

        assert!((min.x - 0.48).abs() < 1e-12 && (max.x - 0.76).abs() < 1e-12);
        assert!((min.y - 0.48).abs() < 1e-12 && (max.y - 0.52).abs() < 1e-12);
        assert_eq!(footprint(&[], 10.0, 1000.0), (DVec2::splat(0.5), DVec2::splat(0.5)));
    }

    #[test]
    fn the_anchor_and_the_scale_put_the_model_s_origin_at_the_position() {
        // Decoded positions are relative to the anchor: the model's origin is at -anchor, where the instance stands
        let anchor = DVec3::new(1.0, -2.0, 3.0);
        let m = instance(30.0, 10.0, -5.0, 2.5).matrix(anchor);

        assert!(close(m.transform_point3(-anchor), DVec3::ZERO));

        // A point 1 m above the origin: 2.5 m up, whatever the heading (pitch and roll off)
        let m = instance(123.0, 0.0, 0.0, 2.5).matrix(anchor);

        assert!(close(m.transform_point3(-anchor + UP), DVec3::new(0.0, 0.0, 2.5)));
    }

    #[test]
    fn instances_are_handed_over_from_their_origin_with_the_ground_under_them() {
        let instances = Instance::parse(&[
            2.424_573,
            48.845_726,
            10.0,
            0.0,
            0.0,
            0.0,
            1.0,
            // Not a number: left out, its index kept
            f64::NAN,
            48.0,
            0.0,
            0.0,
            0.0,
            0.0,
            1.0,
            2.425,
            48.846,
            0.0,
            45.0,
            0.0,
            0.0,
            3.0,
        ]);
        let origin = origin_of(&instances);
        // The relief 100 m high everywhere
        let data = instance_data(&instances, DVec3::ZERO, origin, |_| Some(100.0));
        let floats = INSTANCE_FLOATS;

        assert_eq!(data.len(), 3 * floats);
        // The origin halfway between the two instances standing; the first 110 m up, its offset from it small
        let (a, b) = (mercator(2.424_573, 48.845_726), mercator(2.425, 48.846));

        assert!((origin - (a + b) / 2.0).length() < 1e-12);
        assert!((f64::from(data[0]) - (a.x - origin.x)).abs() < 1e-12);
        // Its offset's low part (exact with the high one), its latitude's cosine and sine
        assert!((f64::from(data[0]) + f64::from(data[15]) - (a.x - origin.x)).abs() < 1e-15);
        assert!((f64::from(data[17]) - 48.845_726f64.to_radians().cos()).abs() < 1e-7);
        assert!((f64::from(data[18]) - 48.845_726f64.to_radians().sin()).abs() < 1e-7);
        assert!((data[2] - 110.0).abs() < 1e-4);
        // The second all zeros (drawn as nothing)
        assert!(data[floats..2 * floats].iter().all(|&v| v == 0.0));
        // The third's model matrix: 3 m to a metre, turned by its heading
        let column = DVec3::new(
            f64::from(data[2 * floats + 3]),
            f64::from(data[2 * floats + 4]),
            f64::from(data[2 * floats + 5]),
        );

        assert!((column.length() - 3.0).abs() < 1e-6);
        // None standing: the center of the world
        assert_eq!(origin_of(&instances[1..2]), DVec2::splat(0.5));
    }

    fn standing(lon: f64, lat: f64) -> Instance {
        Instance {
            lon,
            lat,
            ..instance(0.0, 0.0, 0.0, 1.0)
        }
    }

    fn camera_view(lon: f64, lat: f64, zoom: f64) -> View {
        let mut camera = isard_map::camera::Camera::new(lon, lat, zoom);

        camera.width = 800.0;
        camera.height = 600.0;
        camera.pitch = 50.0;

        camera.view()
    }

    #[test]
    fn instances_off_screen_are_left_out() {
        let view = camera_view(2.424_573, 48.845_726, 17.0);
        // At the center, a kilometre east (off screen at zoom 17), and behind the camera
        let instances = [
            standing(2.424_573, 48.845_726),
            standing(2.438, 48.845_726),
            standing(2.424_573, 48.83),
        ];

        assert_eq!(visible(&instances, &|_| 0.0, 10.0, (&view, 300.0)), vec![0]);
    }

    #[test]
    fn a_model_reaching_into_the_view_is_kept() {
        let view = camera_view(2.424_573, 48.845_726, 17.0);
        // 600 m east of the center: out with a 10 m model, in with a 1 km one (or a 10 m one scaled 100 times)
        let east = standing(2.4328, 48.845_726);

        assert_eq!(visible(&[east], &|_| 0.0, 10.0, (&view, 300.0)), Vec::<u32>::new());
        assert_eq!(visible(&[east], &|_| 0.0, 1000.0, (&view, 300.0)), vec![0]);
        assert_eq!(
            visible(&[Instance { scale: 100.0, ..east }], &|_| 0.0, 10.0, (&view, 300.0)),
            vec![0]
        );
    }

    #[test]
    fn a_model_lost_in_the_distance_is_left_out() {
        // At the center, zoomed out to 9 (some 300 m a pixel): a 10 m tree under a pixel, a 1 km one kept
        let view = camera_view(2.424_573, 48.845_726, 9.0);
        let tree = standing(2.424_573, 48.845_726);

        assert_eq!(visible(&[tree], &|_| 0.0, 10.0, (&view, 300.0)), Vec::<u32>::new());
        assert_eq!(visible(&[tree], &|_| 0.0, 1000.0, (&view, 300.0)), vec![0]);
        // Close by, at zoom 17, the 10 m tree is kept
        let near = camera_view(2.424_573, 48.845_726, 17.0);

        assert_eq!(visible(&[tree], &|_| 0.0, 10.0, (&near, 300.0)), vec![0]);
    }

    #[test]
    fn a_clip_on_the_frames_time_runs_from_when_it_started_at_its_speed() {
        let mut layer = ModelLayer::default();

        layer.set_animation(Some(Animation {
            clip: "walk".to_owned(),
            speed: 2.0,
            clock: false,
            since: 1000.0,
        }));
        assert!(layer.advance(1000.0));
        assert_eq!(layer.pose(), Some(("walk", 0.0)));
        assert!(layer.advance(1500.0));
        assert_eq!(layer.pose(), Some(("walk", 1.0)));
    }

    #[test]
    fn a_clip_given_to_a_layer_made_again_plays_on_where_it_was() {
        let clip = Animation {
            clip: "walk".to_owned(),
            speed: 1.0,
            clock: false,
            since: 1000.0,
        };
        let mut again = ModelLayer::default();

        again.set_animation(Some(clip));
        again.advance(4000.0);
        assert_eq!(again.pose(), Some(("walk", 3.0)));
    }

    #[test]
    fn a_clip_on_the_clock_follows_the_maps_time_and_asks_no_frame() {
        let mut layer = ModelLayer::default();

        layer.set_animation(Some(Animation {
            clip: String::new(),
            speed: 0.5,
            clock: true,
            since: 0.0,
        }));
        assert!(layer.place_at(10_000.0));
        assert!(!layer.place_at(10_000.0));
        assert!(!layer.advance(20_000.0));
        assert_eq!(layer.pose(), Some(("", 5.0)));
    }

    #[test]
    fn a_held_clip_or_none_asks_no_frame() {
        let mut layer = ModelLayer::default();

        assert!(!layer.advance(0.0));
        assert_eq!(layer.pose(), None);
        layer.set_animation(Some(Animation {
            clip: String::new(),
            speed: 0.0,
            clock: false,
            since: 0.0,
        }));
        assert!(!layer.advance(0.0));
        assert_eq!(layer.pose(), Some(("", 0.0)));
    }

    #[test]
    fn an_ifc_models_storeys_above_those_shown_are_not_drawn() {
        let mut layer = ModelLayer::new(Vec::new(), true);

        layer.add_primitive_storeys(0, 1);
        layer.add_primitive_storeys(1, 2);
        layer.add_primitive_storeys(2, 1);
        assert!((0..4).all(|k| layer.shows_primitive(k)));
        layer.set_storeys_up_to(Some(1));
        assert_eq!(
            (0..5).map(|k| layer.shows_primitive(k)).collect::<Vec<_>>(),
            [true, true, true, false, true]
        );
    }
}
