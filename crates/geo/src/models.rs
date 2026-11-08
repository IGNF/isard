//! The instances of a model layer (a glTF model drawn at many positions): where and how each stands, as the page gives
//! them, and as the engines' vertex shaders read them (their offsets from the layer's origin, their model matrices)

pub mod paths;

use crate::view::anchor::split;
use crate::view::camera::{View, mercator};
use crate::view::tiles::frustum_planes;
use glam::{DMat4, DVec2, DVec3};
use std::f64::consts::PI;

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
        DMat4::from_rotation_z(-self.heading.to_radians())
            * DMat4::from_rotation_x(self.pitch.to_radians())
            * DMat4::from_rotation_y(self.roll.to_radians())
            * DMat4::from_scale(DVec3::splat(self.scale))
            // The decoder turns glTF's front (+Z) to the south: half a turn faces it north
            * DMat4::from_rotation_z(PI)
            * DMat4::from_translation(anchor)
    }
}

/// The instances' footprint (Mercator, its corners): `reach` metres (a model's, at scale 1) times each one's scale
/// around it, on a body of `circumference` metres; the center of the world without any
#[must_use]
pub fn footprint(instances: &[Instance], reach: f64, circumference: f64) -> (DVec2, DVec2) {
    let (min, max) = instances.iter().filter(|i| i.valid()).fold(
        (DVec2::splat(f64::INFINITY), DVec2::splat(f64::NEG_INFINITY)),
        |(min, max), i| {
            let at = mercator(i.lon, i.lat);
            let r = reach * i.scale.abs() / (circumference * i.lat.to_radians().cos());

            (min.min(at - r), max.max(at + r))
        },
    );

    if min.x <= max.x {
        (min, max)
    } else {
        (DVec2::splat(0.5), DVec2::splat(0.5))
    }
}

/// Floats per instance in the GPU's buffer: its Mercator offset from the layer's origin, its altitude (metres, the relief
/// under it included), its model matrix (`Instance::matrix`: three columns, then the translation), the offset's low part
/// (`overlay::split`), the cosine and sine of its latitude and longitude
pub const INSTANCE_FLOATS: usize = 21;

/// The middle of the instances (Mercator; the center of the world without any): the layer's origin, their offsets
/// small from it in f32
#[must_use]
pub fn origin_of(instances: &[Instance]) -> DVec2 {
    let (min, max) = instances.iter().filter(|i| i.valid()).fold(
        (DVec2::splat(f64::INFINITY), DVec2::splat(f64::NEG_INFINITY)),
        |(min, max), i| {
            let m = mercator(i.lon, i.lat);

            (min.min(m), max.max(m))
        },
    );

    if min.x <= max.x {
        (min + max) / 2.0
    } else {
        DVec2::splat(0.5)
    }
}

/// The instances as the vertex shader reads them (`INSTANCE_FLOATS` each), from `origin`; `anchor` the mesh's, `ground`
/// the altitude of the relief under instance `i` (metres, as drawn). One left out (not a number) all zeros: it keeps its
/// index, which the picking gives back
#[must_use]
pub fn instance_data(
    instances: &[Instance],
    anchor: DVec3,
    origin: DVec2,
    ground: impl Fn(usize) -> Option<f64>,
) -> Vec<f32> {
    let mut out = Vec::with_capacity(instances.len() * INSTANCE_FLOATS);

    for (i, instance) in instances.iter().enumerate() {
        if !instance.valid() {
            out.extend([0.0; INSTANCE_FLOATS]);
            continue;
        }

        let offset = mercator(instance.lon, instance.lat) - origin;
        let ((x, x_lo), (y, y_lo)) = (split(offset.x), split(offset.y));
        let model = instance.matrix(anchor);
        let (sin_lat, cos_lat) = instance.lat.to_radians().sin_cos();
        let (sin_lon, cos_lon) = instance.lon.to_radians().sin_cos();

        out.extend([x, y, (instance.altitude + ground(i).unwrap_or(0.0)) as f32]);
        for column in [model.x_axis, model.y_axis, model.z_axis, model.w_axis] {
            out.extend([column.x as f32, column.y as f32, column.z as f32]);
        }
        out.extend([x_lo, y_lo]);
        out.extend([cos_lat, sin_lat, cos_lon, sin_lon].map(|t| t as f32));
    }

    out
}

/// Pixels of radius under which an instance is too small to draw (`visible`): a tree 2 pixels across on the horizon
pub const SMALLEST_PIXELS: f64 = 1.0;

/// The instances `view` can show (their indices, in order): those whose sphere, `reach` metres (a model's, at scale 1)
/// times their scale round their foot at `altitude(i)` (metres, the relief under it included), is not wholly beyond one
/// of the view's planes, nor smaller than `SMALLEST_PIXELS` in its target, `half_height` pixels from its middle to its
/// top. The others are left out of its draws: a camera's off screen or lost in the distance, a sun's out of its shadow
/// map or under one of its texels
#[must_use]
pub fn visible(
    instances: &[Instance],
    altitude: &dyn Fn(usize) -> f64,
    reach: f64,
    (view, half_height): (&View, f64),
) -> Vec<u32> {
    let planes = frustum_planes(view);
    let circumference = view.body.circumference();
    // Clip units per unit of the local frame, up the target: the projection's focal length (a perspective's over the
    // distance, `w`)
    let m = view.view_proj;
    let focal = DVec3::new(m.x_axis.y, m.y_axis.y, m.z_axis.y).length() * half_height;

    instances
        .iter()
        .enumerate()
        .filter(|(i, instance)| {
            if !instance.valid() {
                return false;
            }

            let at = view.surface(mercator(instance.lon, instance.lat), altitude(*i) * view.vertical);
            // Pixels a metre across (Mercator's scale there) and up, the larger
            let across = view.world_size / (circumference * instance.lat.to_radians().cos());
            let radius = reach * instance.scale.abs() * across.max(view.vertical);

            let w = (m * at.extend(1.0)).w.abs().max(f64::MIN_POSITIVE);

            radius * focal / w >= SMALLEST_PIXELS && planes.iter().all(|p| p.truncate().dot(at) + p.w >= -radius)
        })
        .map(|(i, _)| i as u32)
        .collect()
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
        let mut camera = crate::view::camera::Camera::new(lon, lat, zoom);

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
}
