//! Projectors: a camera's image (a video, a photo) thrown onto the scene from where the camera stood, as it saw it.
//! What the page sets (the camera's place, its heading, tilt and roll, its angles of view, its range), and the view
//! from it in the local frame of the camera's view: the engines draw the solid scene's depth from there and lay the
//! image over the pixels that view sees

use super::LATITUDE_MAX;
use glam::{DQuat, DVec2, DVec3};
use isard_graphic_engine::renderer::projections::projectors::ProjectorFrame;
use isard_map::camera::View;
use isard_map::camera::observer::{Cone, Eye, Observer};
use isard_map::ground::AltitudeReference;
use isard_rhi::memory::Object;
use serde::{Deserialize, Serialize};

/// How far above or below its reference (the sea, the ellipsoid; above alone for the ground) a projector may stand,
/// metres: higher than any aircraft
const FARTHEST_HEIGHT: f64 = 100_000.0;

/// A camera an image is thrown from, as it saw the scene: what it leaves out takes the projector's defaults. The page
/// gives it as JSON (`addProjectedImage`, `addVideo`), `klvCamera` makes it from a drone video's metadata
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(isard_api, api(record, module = "imagery", json))]
pub struct ProjectorCamera {
    /// Where it stands
    #[cfg_attr(isard_api, api(ts = "LonLat"))]
    pub position: [f64; 2],
    /// Metres above the ground (default 10), or above sea level
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<f64>,
    /// What `height` is above: `'ground'`, the relief under it (the default), or `'sea'` (an aircraft's altitude)
    #[cfg_attr(isard_api, api(ts = "'ground' | 'sea'"))]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub altitude_reference: Option<AltitudeReference>,
    /// Metres it throws the image to (default 500)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub range: Option<f64>,
    /// Degrees clockwise from north it looks (default 0)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<f64>,
    /// Degrees above the horizon it looks, negative below (default 0)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tilt: Option<f64>,
    /// Degrees about its axis, its right side down (default 0)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roll: Option<f64>,
    /// Angle of view across, degrees (default 60)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fov: Option<f64>,
    /// Angle of view up and down, degrees (default: from `fov` and the image's width and height)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vertical_fov: Option<f64>,
}

impl ProjectorCamera {
    /// The camera of an image that has none yet (a drone video's before its metadata is read): at longitude and
    /// latitude 0, seeing 1 m, so that nothing shows
    pub const NOWHERE: Self = Self {
        position: [0.0, 0.0],
        height: None,
        altitude_reference: None,
        range: Some(1.0),
        direction: None,
        tilt: None,
        roll: None,
        fov: Some(1.0),
        vertical_fov: None,
    };
}

/// A camera an image is thrown from
#[derive(Clone, Copy, Debug)]
pub struct Projector {
    /// Where it stands (metres above its `reference`) and how far it throws
    pub observer: Observer,
    /// Where it looks, and its angles of view
    pub cone: Cone,
    /// Degrees about its axis, its right side down
    pub roll: f64,
    /// What its height is above (the sea: an aircraft's altitude)
    pub reference: AltitudeReference,
}

impl Projector {
    /// The projector of `camera`, its defaults filled and its values held within reach; its angle of view up, where
    /// not given, from the one across and the image's `size` (width, height in pixels; 16:9 before it is known)
    #[must_use]
    pub fn from_camera(camera: &ProjectorCamera, size: Option<(u32, u32)>) -> Self {
        let or = |value: Option<f64>, default: f64| value.filter(|v| v.is_finite()).unwrap_or(default);
        let aspect = size
            .filter(|&(width, height)| width > 0 && height > 0)
            .map_or(9.0 / 16.0, |(width, height)| f64::from(height) / f64::from(width));
        let across = camera.fov.unwrap_or(60.0);
        let up = camera
            .vertical_fov
            .unwrap_or_else(|| 2.0 * ((across / 2.0).to_radians().tan() * aspect).atan().to_degrees());

        // Above the ground; from the sea or the ellipsoid, the ground itself may be below 0
        let lowest = if camera.altitude_reference.unwrap_or_default() == AltitudeReference::Ground {
            0.0
        } else {
            -FARTHEST_HEIGHT
        };

        Self {
            observer: Observer {
                position: DVec2::new(
                    or(Some(camera.position[0]), 0.0),
                    or(Some(camera.position[1]), 0.0).clamp(-LATITUDE_MAX, LATITUDE_MAX),
                ),
                height: or(camera.height, 10.0).clamp(lowest, FARTHEST_HEIGHT),
                range: or(camera.range, 500.0).clamp(1.0, 100_000.0),
                cone: None,
            },
            cone: Cone {
                heading: or(camera.direction, 0.0),
                tilt: or(camera.tilt, 0.0).clamp(-90.0, 90.0),
                across: or(Some(across), 60.0).clamp(1.0, 170.0),
                up: or(Some(up), 40.0).clamp(1.0, 170.0),
            },
            roll: or(camera.roll, 0.0),
            reference: camera.altitude_reference.unwrap_or_default(),
        }
    }

    /// Its axes in the local frame (x east, y south, z up), rolled: right, up, forward. Looking straight down, the
    /// heading still turns it (its up towards the heading)
    #[must_use]
    pub fn axes(&self) -> [DVec3; 3] {
        let [right, up, forward] = self.cone.axes();
        let roll = DQuat::from_axis_angle(forward, -self.roll.to_radians());

        [roll * right, roll * up, forward]
    }

    /// The view from it in the local frame of `view` (`eye` its eye there): the scene within its angles of view, from
    /// its near plane to its range. As the viewshed's faces, mirrored across (the local frame's y is south): its right
    /// at clip x = -1, the image's u is `0.5 - x / 2`
    #[must_use]
    pub fn view(&self, view: &View, eye: &Eye) -> View {
        let [_, up, forward] = self.axes();
        let (x, y) = self.cone.tangents();

        view.looking((eye.eye, forward, up), (2.0 * y.atan(), x / y), (eye.near, eye.far))
    }

    /// Its eye in the local frame of `view`, `from` the altitude its height is counted from (metres,
    /// `AltitudeReference::origin`)
    #[must_use]
    pub fn eye(&self, view: &View, from: f64) -> Eye {
        self.observer.eye(view, from)
    }

    /// The view from it in the local frame of `view` (its depth of the solid scene is drawn from there), and what its
    /// pass reads of a frame on a canvas of `canvas` (device pixels): `ground` what its height is above (`eye`), `flat`
    /// whether the scene is (no relief, no globe), its image at `opacity`, `camera_depth` the camera's depth of the
    /// solid scene
    #[must_use]
    pub fn frame(
        &self,
        view: &View,
        (ground, flat): (f64, bool),
        (canvas, opacity): ((u32, u32), f32),
        camera_depth: Object,
    ) -> (View, ProjectorFrame) {
        let eye = self.eye(view, ground);
        let from = self.view(view, &eye);
        let frame = ProjectorFrame {
            inverse: view.inverse,
            view_proj: from.view_proj,
            eye: eye.eye,
            flat,
            reach: (eye.range, eye.near, eye.far, eye.per_metre),
            canvas,
            opacity,
            camera_depth,
        };

        (from, frame)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A camera at `position` and `height`, looking `direction`, `tilt`, its angles of view `fov`, `up`
    fn camera(
        position: [f64; 2],
        (height, range): (f64, f64),
        (direction, tilt): (f64, f64),
        (fov, up): (f64, f64),
    ) -> ProjectorCamera {
        ProjectorCamera {
            position,
            height: Some(height),
            range: Some(range),
            direction: Some(direction),
            tilt: Some(tilt),
            fov: Some(fov),
            vertical_fov: Some(up),
            ..ProjectorCamera::default()
        }
    }

    #[test]
    fn a_camera_and_its_defaults() {
        let given = ProjectorCamera {
            position: [2.0, 48.0],
            height: Some(f64::NAN),
            range: Some(300.0),
            direction: Some(90.0),
            tilt: Some(-30.0),
            ..ProjectorCamera::default()
        };
        let p = Projector::from_camera(&given, None);

        assert!((p.observer.height - 10.0).abs() < 1e-12);
        assert!((p.observer.range - 300.0).abs() < 1e-12);
        // Its angle up from the one across on a 16:9 image
        assert!((p.cone.across - 60.0).abs() < 1e-12 && (p.cone.up - 35.983_397_771_357_62).abs() < 1e-9);
        assert!(p.roll.abs() < 1e-12);
        assert_eq!(p.reference, AltitudeReference::Ground);
    }

    #[test]
    fn a_height_is_below_0_only_above_the_ellipsoid_or_the_sea() {
        // 20 m above the sea at Fort-de-France, whose geoid is 38.25 m under the ellipsoid (PROJ, RAMART2016)
        let height = |altitude_reference| {
            let given = ProjectorCamera {
                position: [-61.07, 14.61],
                height: Some(-18.25),
                altitude_reference,
                ..ProjectorCamera::default()
            };

            Projector::from_camera(&given, None).observer.height
        };

        assert_eq!(height(Some(AltitudeReference::Ellipsoid)), -18.25);
        assert_eq!(height(Some(AltitudeReference::Sea)), -18.25);
        assert_eq!((height(None), height(Some(AltitudeReference::Ground))), (0.0, 0.0));
    }

    #[test]
    fn a_roll_turns_the_image_about_the_axis() {
        let mut p = Projector::from_camera(&camera([0.0, 0.0], (10.0, 100.0), (90.0, 0.0), (60.0, 40.0)), None);
        let [right, up, forward] = p.axes();

        // Looking east: the right south, the up up
        assert!((forward - DVec3::X).length() < 1e-9);
        assert!((right - DVec3::Y).length() < 1e-9 && (up - DVec3::Z).length() < 1e-9);
        // Its right side down by 90°: the right now down, the up south
        p.roll = 90.0;

        let [right, up, _] = p.axes();

        assert!((right - DVec3::NEG_Z).length() < 1e-9, "{right}");
        assert!((up - DVec3::Y).length() < 1e-9, "{up}");
    }

    #[test]
    fn its_view_sees_along_its_axis_within_its_angles() {
        let view = isard_map::camera::Camera::new(0.0, 0.0, 17.0).view();
        let p = Projector::from_camera(&camera([0.0, 0.0], (10.0, 100.0), (90.0, 0.0), (90.0, 60.0)), None);
        let eye = Eye {
            eye: DVec3::ZERO,
            per_metre: 1.0,
            range: 100.0,
            near: 0.5,
            far: 105.0,
        };
        let m = p.view(&view, &eye).view_proj;
        let at = |q: DVec3| {
            let c = m * q.extend(1.0);

            c.truncate() / c.w
        };

        // Straight ahead: the middle of the image, between its planes
        let ahead = at(DVec3::new(50.0, 0.0, 0.0));

        assert!(ahead.x.abs() < 1e-9 && ahead.y.abs() < 1e-9 && ahead.z > -1.0 && ahead.z < 1.0);
        // 45° to its right (south): the image's right edge (mirrored: x = -1); 30° up: its top edge
        assert!((at(DVec3::new(50.0, 50.0, 0.0)).x + 1.0).abs() < 1e-9);
        assert!((at(DVec3::new(50.0, 0.0, 50.0 * 30f64.to_radians().tan())).y - 1.0).abs() < 1e-9);
    }
}
