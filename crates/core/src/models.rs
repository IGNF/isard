//! The instances of a model layer (a glTF model drawn at many positions): where and how each stands, as the page gives
//! them, and as the engines' vertex shaders read them (their offsets from the layer's origin, their model matrices)

pub mod paths;
#[cfg(test)]
mod tests;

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
            // Pixels a metre across (the plane's scale there) and up, the larger
            let across = view.pixels_per_metre(instance.lat);
            let radius = reach * instance.scale.abs() * across.max(view.vertical);

            let w = (m * at.extend(1.0)).w.abs().max(f64::MIN_POSITIVE);

            radius * focal / w >= SMALLEST_PIXELS && planes.iter().all(|p| p.truncate().dot(at) + p.w >= -radius)
        })
        .map(|(i, _)| i as u32)
        .collect()
}
